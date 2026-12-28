//! Speech output with the voices built into Windows.
use crate::audio::Player;
use anyhow::{Context, Result};
use skyfall_core::VoiceEvent;
use std::{sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering::SeqCst}, mpsc}, time::{Duration, Instant}};
use windows::{Media::SpeechSynthesis::{SpeechAppendedSilence, SpeechSynthesizer}, Storage::Streams::DataReader, core::HSTRING};

/// Room echo and the output buffer outlive the last sample we send.
const TAIL: Duration = Duration::from_millis(800);

#[derive(Default)]
struct State { spoken: String, ended: Option<Instant> }

#[derive(Clone)]
pub struct Speech { queue: mpsc::Sender<(u64, String, f32)>, turn: Arc<AtomicU64>, state: Arc<Mutex<State>>, quiet: Arc<AtomicBool> }

impl Speech {
    pub fn start(emit: Arc<dyn Fn(VoiceEvent) + Send + Sync>) -> Result<Self> {
        let (queue, jobs) = mpsc::channel::<(u64, String, f32)>();
        let (turn, state) = (Arc::new(AtomicU64::new(0)), Arc::new(Mutex::new(State::default())));
        let me = Self { queue, turn: turn.clone(), state: state.clone(), quiet: Arc::default() };
        let quiet = me.quiet.clone();
        std::thread::Builder::new().name("voice-speech".into()).spawn(move || {
            while let Ok((id, text, rate)) = jobs.recv() {
                let keep = || turn.load(SeqCst) == id;
                if !keep() { continue }
                *state.lock().unwrap() = State { spoken: text.clone(), ended: None };
                emit(VoiceEvent::SpeakingStarted);
                if let Err(e) = say(&text, rate, keep, &quiet) { emit(VoiceEvent::Error { message: format!("speech output: {e:#}") }) }
                state.lock().unwrap().ended = Some(Instant::now());
                emit(VoiceEvent::SpeakingFinished);
            }
        })?;
        Ok(me)
    }
    pub fn speak(&self, text: String, rate: f32) { let _ = self.queue.send((self.turn.load(SeqCst), text, rate)); }
    /// Lowers the voice to a quarter, heard within the 50 ms output buffer.
    pub fn duck(&self, quiet: bool) { self.quiet.store(quiet, SeqCst) }
    /// Cuts the sound and forgets everything queued.
    pub fn stop(&self) { self.turn.fetch_add(1, SeqCst); }
    /// The text being spoken, or just spoken.
    pub fn audible(&self) -> Option<String> {
        let s = self.state.lock().unwrap();
        (!s.spoken.is_empty() && s.ended.is_none_or(|t| t.elapsed() < TAIL)).then(|| s.spoken.clone())
    }
}

fn say(text: &str, rate: f32, keep: impl Fn() -> bool, quiet: &AtomicBool) -> Result<()> {
    let voice = SpeechSynthesizer::new()?;
    voice.Options()?.SetSpeakingRate(f64::from(rate.clamp(0.5, 3.0)))?;
    voice.Options()?.SetAppendedSilence(SpeechAppendedSilence::Min)?;
    let mut player: Option<Player> = None;
    for s in sentences(text) {
        if !keep() { break }
        let wav = synthesize(&voice, s)?;
        let (rate, pcm) = pcm(&wav).context("Windows returned an unknown sound format")?;
        if player.is_none() { player = Some(Player::new(rate)?) }
        player.as_ref().unwrap().play(pcm, &keep, quiet)?;
    }
    player.map_or(Ok(()), |p| p.drain(&keep))
}

fn synthesize(voice: &SpeechSynthesizer, text: &str) -> Result<Vec<u8>> {
    let stream = voice.SynthesizeTextToStreamAsync(&HSTRING::from(text))?.join()?;
    let size = stream.Size()? as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.join()?;
    let mut wav = vec![0; size as usize];
    reader.ReadBytes(&mut wav)?;
    Ok(wav)
}

/// Sample rate and samples of a 16-bit mono RIFF file.
fn pcm(wav: &[u8]) -> Option<(usize, &[u8])> {
    let (mut at, mut rate) = (12, None);
    loop {
        let (id, len) = (wav.get(at..at + 4)?, u32::from_le_bytes(wav.get(at + 4..at + 8)?.try_into().ok()?) as usize);
        let body = wav.get(at + 8..)?;
        match id {
            b"fmt " if body.get(..4)? == [1, 0, 1, 0] && body.get(14..16)? == [16, 0] => rate = Some(u32::from_le_bytes(body.get(4..8)?.try_into().ok()?) as usize),
            b"data" => return Some((rate?, &body[..len.min(body.len())])),
            _ => {}
        }
        at += 8 + len + len % 2;
    }
}

/// Short pieces, so that sound starts early.
fn sentences(text: &str) -> Vec<&str> {
    let (mut out, mut from) = (Vec::new(), 0);
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let end = i + c.len_utf8();
        let gap = chars.peek().is_none_or(|(_, n)| n.is_whitespace());
        if c == '\n' || c == '।' || (gap && (".!?".contains(c) || (end - from > 200 && ",;:".contains(c)))) { out.push(&text[from..end]); from = end }
    }
    out.push(&text[from..]);
    out.into_iter().map(str::trim).filter(|s| s.chars().any(char::is_alphanumeric)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splits_sentences_but_not_numbers() {
        assert_eq!(sentences("Done. Version 2.5 is open!\n\nWhat next? ok"), ["Done.", "Version 2.5 is open!", "What next?", "ok"]);
        assert!(sentences(" ... ").is_empty());
    }
    #[test]
    fn synthesizes_real_sound_with_the_built_in_voice() {
        wasapi::initialize_mta().ok().unwrap();
        let wav = synthesize(&SpeechSynthesizer::new().unwrap(), "Hello there").unwrap();
        let (rate, data) = pcm(&wav).unwrap();
        assert!(rate >= 16_000 && data.len() > rate / 2, "{rate} {}", data.len());
        assert!(pcm(b"not a wav").is_none());
    }
}
