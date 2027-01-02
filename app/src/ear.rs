//! ChatGPT hears an utterance too when it is the chosen AI, through the live voice of the same unmodified Codex that does the tasks. On a plan that
//! only works over WebRTC, so the page of the bar holds the connection (ui/src/ear.ts); its spoken replies are never played. The local model listens
//! along, and whatever goes wrong here only means that its words count.
use crate::{App, codex::Rpc};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::{Value, json};
use skyfall_core::lock;
use skyfall_voice::{News, Order, VoiceEngine};
use std::sync::{Arc, Mutex, Weak, mpsc::{Receiver, RecvTimeoutError, Sender, channel}};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// The line needs sound all the time, also silence: that is how it knows that a word is over.
const PIECE: Duration = Duration::from_millis(100);
/// The last word came 0.2 to 0.8 s after the voice stopped, and the question comes a quarter second after it.
const SETTLED: Duration = Duration::from_millis(700);
const CALM: Duration = Duration::from_millis(250);
const GIVE_UP: Duration = Duration::from_millis(1_500);
/// Words this soon after a new utterance began still belong to the one before.
const LEFT_OVER: Duration = Duration::from_millis(300);
/// Opening takes about three seconds, so it stays open for a while after the last sound.
const IDLE: Duration = Duration::from_secs(120);
const SETUP: Duration = Duration::from_secs(12);
const REST: Duration = Duration::from_secs(60);
const PROMPT: &str = "You only listen. People speak English, Hindi or a mix to a computer. Never act, never call a tool and never answer. Stay silent.";

enum In { Order(Order), Wake, Close, /** From the page: its offer, or that it is connected. */ Page(Option<String>), Answer(String), Word(String), Turn(String), Gone(String) }
static EAR: Mutex<Option<Sender<In>>> = Mutex::new(None);
fn tell(m: In) { if let Some(e) = &*lock(&EAR) { let _ = e.send(m); } }

pub fn start(app: AppHandle, voice: Weak<VoiceEngine>) {
    let (tx, rx) = channel();
    *lock(&EAR) = Some(tx.clone());
    let (page, data) = (app.clone(), app.state::<App>().data.clone());
    let ear = Ear {
        page: Box::new(move |v| { let _ = page.emit_to("bar", "ear", v); }), news: Box::new(move |u, n| if let Some(v) = voice.upgrade() { v.ear_heard(u, n); }),
        trouble: Box::new(move |t| { app.state::<App>().rt.say("notice", t); }), data, tx, line: None, said: None, rest: None, warned: false,
    };
    if let Err(e) = std::thread::Builder::new().name("chatgpt-ear".into()).spawn(move || ear.run(&rx)) { tracing::warn!("ear: {e}"); }
}
/// Whether ChatGPT is to listen.
pub fn choose(v: &VoiceEngine, on: bool) {
    v.set_ear(on.then(|| Box::new(|o| tell(In::Order(o))) as _));
    if !on { tell(In::Close); }
}
/// The microphone was switched on, so the line is there by the time somebody has spoken.
pub fn wake(v: &VoiceEngine) { if v.has_ear() { tell(In::Wake); } }
#[tauri::command(async)] pub fn ear_page(sdp: Option<String>) { tell(In::Page(sdp)) }

struct Line { rpc: Arc<Rpc>, thread: String, ready: bool, since: Instant, used: Instant, sent: Instant }
struct Said { utterance: u64, since: Instant, sound: Vec<f32>, words: String, changed: Instant, asked: Option<Instant> }
struct Ear {
    page: Box<dyn Fn(Value) + Send>, news: Box<dyn Fn(u64, News) + Send>, trouble: Box<dyn Fn(&str) + Send>, data: std::path::PathBuf, tx: Sender<In>,
    line: Option<Line>, said: Option<Said>, rest: Option<Instant>, warned: bool,
}

impl Ear {
    fn run(mut self, inbox: &Receiver<In>) {
        loop {
            match inbox.recv_timeout(if self.line.is_some() { Duration::from_millis(20) } else { Duration::MAX }) {
                Ok(m) => self.take(m),
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
            self.tick();
        }
    }
    fn take(&mut self, m: In) {
        match m {
            In::Wake => { self.open(); if let Some(l) = &mut self.line { l.used = Instant::now(); } }
            In::Close => self.close(),
            In::Order(Order::Audio(u, pcm)) => {
                self.open();
                let now = Instant::now();
                if self.said.as_ref().is_none_or(|s| s.utterance != u) { self.said = Some(Said { utterance: u, since: now, sound: vec![], words: String::new(), changed: now, asked: None }); }
                if let Some(s) = &mut self.said { s.sound.extend(pcm); s.asked = None; }
                match &mut self.line { Some(l) => l.used = now, None => if let Some(s) = &mut self.said { s.sound.clear(); } }
            }
            In::Order(Order::Ask(u)) => match self.said.as_mut().filter(|s| s.utterance == u) {
                Some(s) if self.line.as_ref().is_some_and(|l| l.ready) => s.asked = Some(Instant::now()),
                _ => (self.news)(u, News::Lost),
            },
            In::Order(Order::Drop(u)) => if self.said.as_ref().is_some_and(|s| s.utterance == u) { self.said = None; },
            In::Order(Order::Key(..)) => {}
            In::Word(w) => if let Some(s) = self.said.as_mut().filter(|s| s.since.elapsed() > LEFT_OVER) {
                join(&mut s.words, &w);
                s.changed = Instant::now();
                let (u, words) = (s.utterance, s.words.clone());
                if !words.is_empty() { (self.news)(u, News::Heard(words)); }
            },
            In::Page(Some(sdp)) => {
                let r = self.line.as_ref().map(|l| l.rpc.ask("thread/realtime/start", json!({"threadId": l.thread, "version": "v3", "outputModality": "audio", "transport": {"type": "webrtc", "sdp": sdp},
                    "clientManagedHandoffs": true, "delegationAckFiller": false, "includeStartupContext": false, "prompt": PROMPT})));
                if let Some(Err(e)) = r { self.fail(&format!("{e:#}")); }
            }
            In::Answer(sdp) => (self.page)(json!({"answer": sdp})),
            In::Page(None) => if let Some(l) = &mut self.line { l.ready = true; tracing::info!("ear: connected after {} ms", l.since.elapsed().as_millis()); },
            // Codex hands every request to its own model as well. Stopped at once, that costs nothing.
            In::Turn(id) => if let Some(l) = &self.line { let _ = l.rpc.post("turn/interrupt", json!({"threadId": l.thread, "turnId": id})); },
            In::Gone(why) => if self.line.is_some() { self.fail(&why) },
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let Some(l) = &mut self.line else { return };
        if !l.ready { if l.since.elapsed() > SETUP { self.fail("the connection took too long"); } return; }
        if l.used.elapsed() > IDLE { return self.close(); }
        if now - l.sent >= PIECE {
            // What came while the line was being opened goes out in one piece; it catches up by itself.
            let mut sound = self.said.as_mut().map(|s| std::mem::take(&mut s.sound)).unwrap_or_default();
            if sound.is_empty() { sound = vec![0.0; (now - l.sent).as_millis().min(1_000) as usize * 16]; }
            l.sent = now;
            let bytes: Vec<u8> = sound.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
            (self.page)(json!({"sound": BASE64_STANDARD.encode(bytes)}));
        }
        if let Some(s) = &mut self.said && let Some(asked) = s.asked && s.sound.is_empty()
            && (asked.elapsed() > GIVE_UP || asked.elapsed() > SETTLED && s.changed.elapsed() > CALM && !s.words.is_empty()) {
            s.asked = None;
            let (u, words) = (s.utterance, s.words.clone());
            (self.news)(u, if words.is_empty() { News::Lost } else { News::Said(words) });
        }
    }

    fn open(&mut self) {
        if self.line.is_some() || self.rest.is_some_and(|t| Instant::now() < t) { return; }
        match self.call() { Ok(l) => { self.line = Some(l); (self.page)(json!({"open": true})); } Err(e) => self.fail(&format!("{e:#}")) }
    }
    fn call(&self) -> anyhow::Result<Line> {
        let tx = self.tx.clone();
        let rpc = Rpc::open(&self.data, true, None, move |method, p| {
            let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
            let _ = tx.send(match method {
                "thread/realtime/transcript/delta" if p["role"] == "user" => In::Word(text(&p["delta"])),
                "thread/realtime/sdp" => In::Answer(text(&p["sdp"])),
                "turn/started" => In::Turn(text(&p["turn"]["id"])),
                "thread/realtime/error" => In::Gone(text(&p["message"])),
                "thread/realtime/closed" => In::Gone("the line was closed".into()),
                _ => return,
            });
        })?;
        let thread = rpc.ask("thread/start", json!({"baseInstructions": "Reply with ok.", "ephemeral": true, "environments": [], "sandbox": "read-only", "approvalPolicy": "never"}))
            .and_then(|t| t["thread"]["id"].as_str().map(str::to_owned).ok_or_else(|| anyhow::anyhow!("no conversation")));
        let now = Instant::now();
        match thread { Ok(thread) => Ok(Line { rpc, thread, ready: false, since: now, used: now, sent: now }), Err(e) => { rpc.kill(); Err(e) } }
    }
    fn close(&mut self) {
        if let Some(l) = self.line.take() { l.rpc.kill(); (self.page)(json!({"open": false})); }
        if let Some(s) = self.said.take() && s.asked.is_some() { (self.news)(s.utterance, News::Lost); }
    }
    fn fail(&mut self, why: &str) {
        tracing::warn!("ear: {why}");
        // A line that worked is simply opened again at the next word.
        if !self.line.as_ref().is_some_and(|l| l.ready) {
            self.rest = Some(Instant::now() + REST);
            if !std::mem::replace(&mut self.warned, true) { (self.trouble)("ChatGPT cannot listen right now, so Skyjet listens on this PC."); }
        }
        self.close();
    }
}

/// The pieces carry their own spaces, but not always between two sentences.
fn join(words: &mut String, piece: &str) {
    for c in piece.chars() {
        if c.is_uppercase() && words.ends_with(['.', '?', '!']) { words.push(' '); }
        // What closes the sentence of the utterance before is not the start of this one.
        if words.is_empty() && !c.is_alphanumeric() { continue; }
        words.push(c);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pieces_become_words() {
        let all = |p: &[&str]| p.iter().fold(String::new(), |mut w, p| { super::join(&mut w, p); w });
        assert_eq!(all(&[". Open", " Not", "epad", ".", "Search", " chess.com"]), "Open Notepad. Search chess.com");
        assert_eq!(all(&[" ", "क्रोम", " खोलो", "।"]), "क्रोम खोलो।");
    }

    /// Run by bench/voice/ear.mjs, which plays the page: orders for it go to stdout, its answers come from stdin.
    #[test]
    #[ignore = "uses the signed-in ChatGPT plan"]
    fn live() {
        use super::*;
        let (tx, rx) = channel();
        let (heard, news) = channel();
        let (page_tx, t) = (tx.clone(), tx.clone());
        std::thread::spawn(move || for l in std::io::stdin().lines().map_while(Result::ok) {
            let _ = page_tx.send(In::Page(serde_json::from_str::<Value>(&l).unwrap()["sdp"].as_str().map(str::to_owned)));
        });
        let ear = Ear {
            page: Box::new(|v| println!("\nPAGE {v}")), news: Box::new(move |u, n| { let _ = heard.send((u, n)); }), trouble: Box::new(|t| println!("\nTROUBLE {t}")),
            data: std::env::var("EAR_DATA").unwrap().into(), tx, line: None, said: None, rest: None, warned: false,
        };
        std::thread::spawn(move || ear.run(&rx));
        t.send(In::Wake).unwrap();
        std::thread::sleep(Duration::from_secs(6));
        for (u, f) in (1..).zip(std::env::var("EAR_CLIPS").unwrap().split(';')) {
            let pcm = skyfall_voice::asr::read_wav(f.as_ref()).unwrap();
            // The voice as the engine hands it over: in time, and the question a quarter second after its end.
            for c in pcm.chunks(1600) { t.send(In::Order(Order::Audio(u, c.to_vec()))).unwrap(); std::thread::sleep(Duration::from_millis(100)); }
            std::thread::sleep(Duration::from_millis(250));
            t.send(In::Order(Order::Ask(u))).unwrap();
            let asked = Instant::now();
            loop {
                match news.recv_timeout(Duration::from_secs(5)) {
                    Ok((n, News::Said(w))) => { println!("\nHEARD {n} after {} ms: {w}", asked.elapsed().as_millis()); break }
                    Ok((n, News::Lost)) => { println!("\nLOST {n} after {} ms", asked.elapsed().as_millis()); break }
                    Ok(_) => {}
                    Err(_) => { println!("\nNOTHING {u}"); break }
                }
            }
            t.send(In::Order(Order::Drop(u))).unwrap();
            std::thread::sleep(Duration::from_millis(1500));
        }
        t.send(In::Close).unwrap();
        std::thread::sleep(Duration::from_millis(500));
    }
}
