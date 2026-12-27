use crate::{asr::{self, Hypothesis, Offline, Streaming}, audio::{self, InputDevice}, echo::{self, rms}, speaker::{self, Speaker}, tts::Speech, turn::{is_noise, Edge, Scene, Turn, VAD_HANGOVER_MS}};
use anyhow::{Context, Result, bail};
use sherpa_onnx::{SileroVadModelConfig, VadModelConfig, VoiceActivityDetector};
use skyfall_core::{VoiceConfig, VoiceEvent};
use std::{collections::VecDeque, path::{Path, PathBuf}, sync::{Arc, RwLock, atomic::{AtomicBool, AtomicU64, Ordering::SeqCst}, mpsc}, thread::{self, JoinHandle}, time::{Duration, Instant}};

/// Silero's window: 32 ms.
const FRAME: usize = 512;
const FRAME_MS: u64 = 32;
/// Audio kept from before the detector opened, so the first syllable is not clipped.
const PRE_ROLL: usize = 16 * 300;
/// The detector needs this much speech before it opens.
const VAD_ONSET_MS: u64 = 50;

/// Speech after the detector opened before the first decode, and between decodes.
const FIRST_LOOK: usize = 16 * 64;
const LOOK_EVERY: usize = 16 * 96;
/// A pause after this much audio settles the words so far.
const SETTLE: usize = 16 * 5_000;

/// Below this a Final is uncertain: with the secondary model on, exactly one more Final with `secondary: true` follows
/// for the same utterance, unless the user speaks again first.
pub const UNCERTAIN: f32 = 0.80;
/// Frames of voice (0.8 s) that are worth a second opinion although no words came out.
const HINDI: usize = 25;
/// Cosine similarity needed to count as the enrolled speaker.
const SAME_SPEAKER: f32 = 0.45;
/// Loudness correlation above which the microphone is hearing our own speakers.
const PLAYBACK: f32 = 0.80;

type Emit = Arc<dyn Fn(VoiceEvent) + Send + Sync>;

#[derive(Clone, Copy, PartialEq)]
enum Source { Microphone, Speakers, Fed }

enum Msg {
    Audio(Source, Vec<f32>, Instant),
    Listening(bool),
    Busy(bool),
    Vocabulary(Vec<String>),
    Hint(bool),
    Release,
    Configure(VoiceConfig),
    Enroll(f32, mpsc::Sender<Result<Vec<f32>>>),
    StopEnroll,
    Quit,
}

enum Second { Model(Option<PathBuf>), Decode { utterance: u64, pcm: Vec<f32>, first: Option<Hypothesis>, voice_end: Instant } }

struct Shared {
    config: RwLock<VoiceConfig>,
    profile: RwLock<Option<Vec<f32>>>,
    listening: AtomicBool,
    quit: AtomicBool,
    /// Bumped to make the capture threads reopen their device.
    device: AtomicU64,
    /// Newest utterance; an older secondary decode is stale.
    utterance: AtomicU64,
}

pub struct VoiceEngine { shared: Arc<Shared>, pipeline: mpsc::Sender<Msg>, speech: Speech, captures: Vec<JoinHandle<()>>, worker: Option<JoinHandle<()>> }

impl VoiceEngine {
    /// Returns at once; `Ready` follows when the models are loaded. The microphone stays closed until `set_listening(true)`.
    /// `on_event` is called from several internal threads.
    pub fn start(cfg: VoiceConfig, on_event: impl Fn(VoiceEvent) + Send + Sync + 'static) -> Result<VoiceEngine> {
        let dir = PathBuf::from(&cfg.model_dir);
        for f in ["silero_vad.onnx", "speaker.onnx", "speech/tokens.txt"] {
            if !dir.join(f).is_file() { bail!("{f} is missing from {}; run scripts/get-models.ps1", dir.display()) }
        }
        let emit: Emit = Arc::new(on_event);
        let shared = Arc::new(Shared { config: RwLock::new(cfg), profile: RwLock::new(speaker::load_profile()), listening: false.into(), quit: false.into(), device: 0.into(), utterance: 0.into() });
        let speech = Speech::start(emit.clone())?;
        let (pipeline, inbox) = mpsc::channel();
        let mut captures = Vec::new();
        for source in [Source::Microphone, Source::Speakers] {
            let (shared, emit, tx) = (shared.clone(), emit.clone(), pipeline.clone());
            captures.push(thread::Builder::new().name("voice-capture".into()).spawn(move || supervise(source, &shared, &emit, &tx))?);
        }
        let (sh, sp) = (shared.clone(), speech.clone());
        let worker = thread::Builder::new().name("voice-pipeline".into()).spawn(move || {
            match Pipeline::new(sh, sp, emit.clone()) {
                Ok(mut p) => { emit(VoiceEvent::Ready); p.run(&inbox) }
                Err(e) => emit(VoiceEvent::Error { message: format!("voice could not start: {e:#}") }),
            }
        })?;
        Ok(Self { shared, pipeline, speech, captures, worker: Some(worker) })
    }

    fn send(&self, m: Msg) { let _ = self.pipeline.send(m); }

    pub fn set_listening(&self, on: bool) {
        self.shared.listening.store(on, SeqCst);
        self.send(Msg::Listening(on));
        self.captures.iter().for_each(|c| c.thread().unpark());
    }
    pub fn set_busy(&self, on: bool) { self.send(Msg::Busy(on)) }
    /// Names and words to favour while recognising.
    pub fn set_vocabulary(&self, words: Vec<String>) { self.send(Msg::Vocabulary(words)) }
    /// Whether the last Partial is a complete command. Forgotten when the words change.
    pub fn set_endpoint_hint(&self, complete: bool) { self.send(Msg::Hint(complete)) }
    /// Push-to-talk was released: finish the current utterance now.
    pub fn end_utterance(&self) { self.send(Msg::Release) }
    pub fn speak(&self, text: impl Into<String>) { self.speech.speak(text.into(), self.shared.config.read().unwrap().voice_rate) }
    pub fn stop_speaking(&self) { self.speech.stop() }
    pub fn configure(&self, cfg: VoiceConfig) { self.send(Msg::Configure(cfg)) }
    pub fn input_devices(&self) -> Result<Vec<InputDevice>> { audio::input_devices() }

    /// Learns the user's voice from `seconds` of speech and stores only its embedding. Blocks until enough was heard.
    pub fn enroll_speaker(&self, seconds: f32) -> Result<()> {
        if !self.shared.listening.load(SeqCst) { bail!("turn the microphone on first") }
        let (tx, rx) = mpsc::channel();
        let seconds = seconds.clamp(3.0, 60.0);
        self.send(Msg::Enroll(seconds, tx));
        let e = rx.recv_timeout(Duration::from_secs_f32(seconds * 3.0 + 10.0)).inspect_err(|_| self.send(Msg::StopEnroll)).context("not enough speech was heard")??;
        speaker::save_profile(&e)?;
        *self.shared.profile.write().unwrap() = Some(e);
        Ok(())
    }
    pub fn delete_speaker(&self) -> Result<()> {
        speaker::delete_profile()?;
        *self.shared.profile.write().unwrap() = None;
        Ok(())
    }
    pub fn speaker_enrolled(&self) -> bool { self.shared.profile.read().unwrap().is_some() }
    /// True only while every Final has been matched against the enrolled voice.
    pub fn verifies_speaker(&self) -> bool { self.shared.config.read().unwrap().verify_speaker && self.speaker_enrolled() }

    /// Tests and benchmarks: sends 16 kHz mono audio through the same pipeline as the microphone. `speakers` is what the
    /// loudspeakers play at the same time. Blocks while feeding; `realtime` paces it like a real microphone.
    pub fn feed(&self, pcm: &[f32], speakers: Option<&[f32]>, realtime: bool) {
        let start = Instant::now();
        for (i, c) in pcm.chunks(160).enumerate() {
            let mut at = Instant::now();
            if realtime {
                at = start + Duration::from_millis(10 * (i as u64 + 1));
                thread::sleep(at.saturating_duration_since(Instant::now()));
            }
            if let Some(s) = speakers.and_then(|s| s.get(i * 160..((i + 1) * 160).min(s.len()))) { self.send(Msg::Audio(Source::Speakers, s.to_vec(), at)) }
            self.send(Msg::Audio(Source::Fed, c.to_vec(), at));
        }
    }
}

impl Drop for VoiceEngine {
    fn drop(&mut self) {
        self.shared.quit.store(true, SeqCst);
        self.speech.stop();
        self.send(Msg::Quit);
        self.captures.iter().for_each(|c| c.thread().unpark());
        let me = thread::current().id();
        for t in self.captures.drain(..).chain(self.worker.take()) { if t.thread().id() != me { let _ = t.join(); } }
    }
}

/// Keeps one capture stream open while listening, and reopens it after the device changes or fails.
fn supervise(source: Source, shared: &Shared, emit: &Emit, tx: &mpsc::Sender<Msg>) {
    let mut failing = false;
    while !shared.quit.load(SeqCst) {
        if !shared.listening.load(SeqCst) { failing = false; thread::park(); continue }
        let epoch = shared.device.load(SeqCst);
        let speakers = source == Source::Speakers;
        let device = if speakers { None } else { shared.config.read().unwrap().input_device.clone() };
        let keep = || shared.listening.load(SeqCst) && !shared.quit.load(SeqCst) && shared.device.load(SeqCst) == epoch;
        let result = audio::capture(device.as_deref(), speakers, keep, |pcm| { failing = false; let _ = tx.send(Msg::Audio(source, pcm, Instant::now())); });
        if let Err(e) = result {
            tracing::warn!(speakers, "capture stopped: {e:#}");
            // Without loopback only the playback comparison is lost, so that failure stays in the log.
            if !failing && !speakers { emit(VoiceEvent::Error { message: format!("microphone: {e:#}") }) }
            failing = true;
            thread::park_timeout(Duration::from_millis(500));
        }
    }
}

/// The part of a long utterance that ended in a pause and is not decoded again.
#[derive(Default)]
struct Settled { samples: usize, text: String, words: f32, confidence: f32 }

impl Settled {
    /// Joins the settled text with a decode of the rest; confidence is weighted by the number of words.
    fn join(&self, h: &Hypothesis) -> Hypothesis {
        let n = h.text.split_whitespace().count() as f32;
        if self.words == 0.0 || n == 0.0 { return if n == 0.0 { Hypothesis { text: self.text.clone(), confidence: self.confidence } } else { h.clone() } }
        Hypothesis { text: format!("{} {}", self.text, h.text), confidence: (self.confidence * self.words + h.confidence * n) / (self.words + n) }
    }
}

struct Enrolling { need: usize, voice: Vec<f32>, reply: mpsc::Sender<Result<Vec<f32>>> }

struct Pipeline {
    shared: Arc<Shared>, speech: Speech, emit: Emit, second: mpsc::Sender<Second>,
    vad: VoiceActivityDetector, model: Offline, speaker: Speaker,
    hotwords: String, vocabulary: Vec<String>, busy: bool,
    pending: Vec<f32>, clock: u64, floor: f32, recent: VecDeque<f32>,
    speakers: VecDeque<echo::Level>, speakers_pending: Vec<f32>, mic: Vec<echo::Level>,
    turn: Turn, heard: Vec<f32>, settled: Settled,
    /// Decode of everything said, valid until the voice returns.
    seen: Option<Hypothesis>, next_look: usize, voiced: usize, voice: bool, enrolling: Option<Enrolling>,
}

fn load(dir: &Path) -> Result<(VoiceActivityDetector, Offline, Speaker)> {
    let vad = VoiceActivityDetector::create(&VadModelConfig {
        silero_vad: SileroVadModelConfig { model: Some(dir.join("silero_vad.onnx").to_string_lossy().into_owned()), threshold: 0.5, min_silence_duration: VAD_HANGOVER_MS as f32 / 1e3,
            min_speech_duration: VAD_ONSET_MS as f32 / 1e3, window_size: FRAME as i32, max_speech_duration: 60.0 },
        sample_rate: asr::RATE, num_threads: 1, provider: Some("cpu".into()), ..Default::default()
    }, 65.0).context("could not load the voice detector")?;
    let model = Offline::load(&dir.join("speech"), 4, "", true)?;
    // The first decode allocates and is slow; the user should not be the one to pay for it.
    model.decode(&[0.0; asr::RATE as usize], "");
    Ok((vad, model, Speaker::load(&dir.join("speaker.onnx"))?))
}

fn second_model(cfg: &VoiceConfig) -> Second { Second::Model(cfg.secondary_enabled.then(|| Path::new(&cfg.model_dir).join("hinglish"))) }

impl Pipeline {
    fn new(shared: Arc<Shared>, speech: Speech, emit: Emit) -> Result<Self> {
        let cfg = shared.config.read().unwrap().clone();
        let (vad, model, speaker) = load(Path::new(&cfg.model_dir))?;
        let (second, jobs) = mpsc::channel();
        let (sh, em) = (shared.clone(), emit.clone());
        thread::Builder::new().name("voice-second".into()).spawn(move || second_opinion(&sh, &em, &jobs))?;
        let _ = second.send(second_model(&cfg));
        Ok(Self { shared, speech, emit, second, vad, model, speaker, hotwords: String::new(), vocabulary: vec![], busy: false, pending: vec![], clock: 0, floor: 0.002,
            recent: VecDeque::new(), speakers: VecDeque::new(), speakers_pending: vec![], mic: vec![], turn: Turn::default(), heard: vec![], settled: Settled::default(), seen: None, next_look: 0, voiced: 0, voice: false, enrolling: None })
    }

    fn run(&mut self, inbox: &mpsc::Receiver<Msg>) {
        let mut listening = false;
        while let Ok(m) = inbox.recv() {
            match m {
                Msg::Audio(Source::Speakers, pcm, at) => self.speakers(&pcm, at),
                // Leftovers from before the microphone was switched off are not listened to.
                Msg::Audio(Source::Microphone, ..) if !listening => {}
                Msg::Audio(_, pcm, at) => self.audio(&pcm, at),
                Msg::Listening(on) => { listening = on; if !on { self.silence() } }
                Msg::Busy(on) => self.busy = on,
                Msg::Hint(complete) => self.turn.hint(complete),
                Msg::Release => self.turn.release(self.clock),
                Msg::Vocabulary(v) => { self.hotwords = self.model.hotwords(&v); self.vocabulary = v }
                Msg::Configure(cfg) => self.configure(cfg),
                Msg::Enroll(seconds, reply) => { self.drop_turn("learning the voice"); self.enrolling = Some(Enrolling { need: (seconds * asr::RATE as f32) as usize, voice: vec![], reply }) }
                Msg::StopEnroll => self.enrolling = None,
                Msg::Quit => return,
            }
        }
    }

    fn configure(&mut self, cfg: VoiceConfig) {
        let old = self.shared.config.read().unwrap().clone();
        if cfg.model_dir != old.model_dir {
            match load(Path::new(&cfg.model_dir)) {
                Ok((vad, model, speaker)) => {
                    self.drop_turn("the speech model changed");
                    (self.vad, self.model, self.speaker) = (vad, model, speaker);
                    self.hotwords = self.model.hotwords(&self.vocabulary);
                }
                Err(e) => return (self.emit)(VoiceEvent::Error { message: format!("kept the old voice settings: {e:#}") }),
            }
        }
        if (cfg.secondary_enabled, &cfg.model_dir) != (old.secondary_enabled, &old.model_dir) { let _ = self.second.send(second_model(&cfg)); }
        let moved = cfg.input_device != old.input_device;
        *self.shared.config.write().unwrap() = cfg;
        if moved { self.shared.device.fetch_add(1, SeqCst); }
    }

    fn speakers(&mut self, pcm: &[f32], at: Instant) {
        self.speakers_pending.extend_from_slice(pcm);
        let mut rest = self.speakers_pending.len();
        for f in self.speakers_pending.as_chunks::<FRAME>().0 {
            rest -= FRAME;
            self.speakers.push_back((at - Duration::from_secs_f64(rest as f64 / 16e3), rms(f)));
        }
        self.speakers_pending.drain(..self.speakers_pending.len() - rest);
        while self.speakers.len() > 1000 { self.speakers.pop_front(); }
    }

    fn audio(&mut self, pcm: &[f32], at: Instant) {
        self.pending.extend_from_slice(pcm);
        while self.pending.len() >= FRAME {
            let f: Vec<f32> = self.pending.drain(..FRAME).collect();
            self.frame(&f, at - Duration::from_secs_f64(self.pending.len() as f64 / 16e3));
        }
    }

    fn frame(&mut self, f: &[f32], at: Instant) {
        self.clock += FRAME_MS;
        let level = rms(f);
        // -60 dB to -10 dB fills the waveform.
        (self.emit)(VoiceEvent::Level { rms: ((level.max(1e-6).log10() * 20.0 + 60.0) / 50.0).clamp(0.0, 1.0) });
        self.vad.accept_waveform(f);
        while !self.vad.is_empty() { self.vad.pop() }
        let voice = self.vad.detected();
        if !voice { self.floor += (level - self.floor) * if level < self.floor { 0.3 } else { 0.03 } }
        self.recent.extend(f);
        while self.recent.len() > PRE_ROLL { self.recent.pop_front(); }
        self.mic.push((at, level));

        if let Some(e) = &mut self.enrolling {
            if voice { e.voice.extend_from_slice(f) }
            if e.voice.len() >= e.need {
                let e = self.enrolling.take().unwrap();
                let _ = e.reply.send(self.speaker.embed(&e.voice).context("the voice could not be analysed"));
            }
            return;
        }

        let sensitivity = self.shared.config.read().unwrap().sensitivity;
        // A new turn must stand out from the room: 9 dB at the lowest sensitivity, nothing extra at the highest.
        let loudest = self.mic.iter().rev().take(6).map(|l| l.1).fold(0.0, f32::max);
        let voice = voice && (self.turn.active() || loudest > self.floor * 10f32.powf(0.45 * (1.0 - sensitivity)));
        let edge = self.turn.frame(self.clock, voice);
        match edge {
            Some(Edge::Start) => {
                let u = self.shared.utterance.fetch_add(1, SeqCst) + 1;
                (self.emit)(VoiceEvent::SpeechStart { utterance: u });
                self.heard = self.recent.iter().copied().collect();
                self.mic.drain(..self.mic.len().saturating_sub(PRE_ROLL / FRAME));
                self.settled = Settled::default();
                self.seen = None;
                self.voiced = 0;
                self.next_look = self.heard.len() + FIRST_LOOK;
            }
            Some(Edge::End) => { self.heard.extend_from_slice(f); self.finish(at) }
            None if self.turn.active() => {
                self.heard.extend_from_slice(f);
                if voice { self.seen = None; self.voiced += 1 }
                let paused = self.voice && !voice;
                // The last look before a pause is what decides whether the command is complete, so it must not be stale.
                if self.heard.len() >= self.next_look && (voice || paused) || paused { self.look(at, paused) }
            }
            None => { let extra = self.mic.len().saturating_sub(64); self.mic.drain(..extra); }
        }
        self.voice = voice;
    }

    /// Decodes what was said so far and reports new words. The next look waits longer than this one took, so
    /// decoding never falls behind the voice.
    fn look(&mut self, at: Instant, paused: bool) {
        let began = Instant::now();
        let h = self.model.decode(&self.heard[self.settled.samples..], &self.hotwords);
        self.next_look = self.heard.len() + LOOK_EVERY.max((began.elapsed().as_secs_f32() * 1.5 * asr::RATE as f32) as usize);
        let whole = self.settled.join(&h);
        if paused { self.seen = Some(whole.clone()) }
        if paused && self.heard.len() - self.settled.samples > SETTLE {
            self.settled = Settled { samples: self.heard.len(), words: whole.text.split_whitespace().count() as f32, confidence: whole.confidence, text: whole.text.clone() };
        }
        if whole.confidence < 0.45 || whole.text == self.turn.text() { return }
        let text = whole.text;
        let (spoken, guarded, playback) = self.scene();
        let owner = self.is_owner();
        let sensitivity = self.shared.config.read().unwrap().sensitivity;
        if self.turn.partial(&text, &Scene { guarded, spoken: &spoken, playback, owner, sensitivity }) { self.interrupt(at) }
        // While guarded, only a proven interruption is the user talking; anything else could be our own echo. The runtime
        // may act on a partial, so a stranger's words stay hidden too.
        if owner && (self.turn.interrupted() || !(guarded || playback)) {
            (self.emit)(VoiceEvent::Partial { utterance: self.shared.utterance.load(SeqCst), text, audio_lag_ms: ms(at.elapsed()) });
        }
    }

    /// What Skyfall says, whether words must earn an interruption, and whether the sound comes from the speakers.
    fn scene(&self) -> (String, bool, bool) {
        let spoken = self.speech.audible();
        let guarded = self.busy || spoken.is_some();
        (spoken.unwrap_or_default(), guarded, echo::follows(&self.mic, &self.speakers) > PLAYBACK)
    }

    fn is_owner(&self) -> bool {
        if !self.shared.config.read().unwrap().verify_speaker { return true }
        let profile = self.shared.profile.read().unwrap().clone();
        profile.is_none_or(|p| self.speaker.embed(&self.heard).is_some_and(|e| speaker::similarity(&p, &e) >= SAME_SPEAKER))
    }

    fn interrupt(&self, at: Instant) {
        self.speech.stop();
        let latency_ms = (self.clock - self.turn.started() + VAD_ONSET_MS) as f32 + ms(at.elapsed());
        (self.emit)(VoiceEvent::Interruption { utterance: self.shared.utterance.load(SeqCst), latency_ms });
    }

    fn finish(&mut self, at: Instant) {
        let h = self.seen.take().unwrap_or_else(|| self.settled.join(&self.model.decode(&self.heard[self.settled.samples..], &self.hotwords)));
        let utterance = self.shared.utterance.load(SeqCst);
        let since = (self.clock - self.turn.last_voice() + VAD_HANGOVER_MS) as f32;
        let (spoken, guarded, playback) = self.scene();
        let owner = self.is_owner();
        let sensitivity = self.shared.config.read().unwrap().sensitivity;
        let sure = !is_noise(&h.text, h.confidence);
        let latency_ms = (self.clock - self.turn.started() + VAD_ONSET_MS) as f32 + ms(at.elapsed());
        let verdict = self.turn.end(if sure { &h.text } else { "" }, &Scene { guarded, spoken: &spoken, playback, owner, sensitivity });
        let heard = std::mem::take(&mut self.heard);
        let voice_end = at - Duration::from_millis(since as u64);
        let second = self.shared.config.read().unwrap().secondary_enabled;
        let reason = match verdict {
            // Parakeet often stays silent on Hindi, so real talking without words goes to the model that knows it.
            Err(_) if (!sure || h.text.is_empty()) && second && owner && !guarded && !playback && self.voiced >= HINDI => {
                let _ = self.second.send(Second::Decode { utterance, pcm: heard, first: None, voice_end });
                return;
            }
            Err(_) if !sure && !h.text.is_empty() => "unclear sound",
            Err(r) => r,
            Ok(late) => {
                if late {
                    self.speech.stop();
                    (self.emit)(VoiceEvent::Interruption { utterance, latency_ms });
                }
                let uncertain = second && h.confidence < UNCERTAIN;
                (self.emit)(VoiceEvent::Final { utterance, text: h.text.clone(), confidence: h.confidence, alternatives: vec![], since_speech_end_ms: since + ms(at.elapsed()), secondary: false });
                if uncertain { let _ = self.second.send(Second::Decode { utterance, pcm: heard, first: Some(h), voice_end }); }
                return;
            }
        };
        (self.emit)(VoiceEvent::Rejected { utterance, reason: reason.into() });
    }

    /// The microphone was switched off.
    fn silence(&mut self) {
        if self.turn.releasing() { self.finish(Instant::now()) }
        self.drop_turn("stopped listening");
        self.enrolling = None;
        self.pending.clear(); self.recent.clear(); self.mic.clear();
        self.vad.reset();
    }

    fn drop_turn(&mut self, reason: &str) {
        if self.turn.active() { (self.emit)(VoiceEvent::Rejected { utterance: self.shared.utterance.load(SeqCst), reason: reason.into() }) }
        self.turn.reset();
        self.heard.clear();
    }
}

fn ms(d: Duration) -> f32 { d.as_secs_f32() * 1e3 }

/// The model knows 40 languages and drifts into others on short clips; the user speaks English and Hindi.
fn plausible(h: &Hypothesis) -> bool {
    !is_noise(&h.text, h.confidence) && h.text.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_ascii() || ('\u{900}'..='\u{97f}').contains(&c))
}

/// `None` as soon as the utterance is out of date.
fn again(m: &Streaming, pcm: &[f32], current: &dyn Fn() -> bool) -> Option<Hypothesis> {
    let mut s = m.stream("", Some("auto"));
    for c in pcm.chunks(asr::RATE as usize / 2) {
        if !current() { return None }
        s.accept(c);
    }
    Some(s.finish())
}

/// Re-decodes uncertain utterances with the larger model, away from the live path.
fn second_opinion(shared: &Shared, emit: &Emit, jobs: &mpsc::Receiver<Second>) {
    let mut model = None;
    while let Ok(job) = jobs.recv() {
        match job {
            Second::Model(dir) => model = dir.and_then(|d| Streaming::load(&d, 4).inspect_err(|e| emit(VoiceEvent::Error { message: format!("second speech model: {e:#}") })).ok()),
            Second::Decode { utterance, pcm, first, voice_end } => {
                let current = &|| shared.utterance.load(SeqCst) == utterance && !shared.quit.load(SeqCst);
                if !current() { continue }
                let better = model.as_ref().and_then(|m| again(m, &pcm, current)).filter(plausible)
                    // Where the first model heard nothing, one word is more likely a laugh than a sentence.
                    .filter(|h| first.is_some() || h.text.split_whitespace().count() > 1);
                if !current() { continue }
                let alternatives = first.iter().map(|h| h.text.clone()).collect();
                match better.or(first) {
                    Some(h) => emit(VoiceEvent::Final { utterance, text: h.text, confidence: h.confidence, alternatives, since_speech_end_ms: ms(voice_end.elapsed()), secondary: true }),
                    None => emit(VoiceEvent::Rejected { utterance, reason: "no words".into() }),
                }
            }
        }
    }
}
