//! Optional: Gemini Live hears an utterance too, because it knows Hindi better than the models on this PC, and says at once what
//! is wanted. Off until the app gives a key. The connection lives on its own thread, opens when somebody speaks and closes after
//! a while without speech. Whatever goes wrong here only means that the local words count.
//! Protocol: https://ai.google.dev/api/live. What was measured is in bench/voice/results.json.
use crate::asr::RATE;
use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::{Value, json};
use skyfall_core::Wish;
use std::{io::ErrorKind, net::{TcpStream, ToSocketAddrs}, sync::{Arc, Mutex, atomic::{AtomicU64, Ordering::SeqCst}, mpsc::{Receiver, RecvTimeoutError, Sender, channel}}, thread, time::{Duration, Instant}};
use tungstenite::{Error, Message, WebSocket, client::IntoClientRequest, http::StatusCode, stream::MaybeTlsStream};

pub const URL: &str = "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";
const MODEL: &str = "models/gemini-4-live";
/// Every turn is billed for the whole conversation so far, so a new one starts after this long without speech.
const IDLE: Duration = Duration::from_secs(60);
/// The first command of a conversation costs 0.0031 dollars. From this price on a new conversation is cheaper: at the next
/// utterance, or already after this long without sound, so that nobody waits for it.
const FULL: f64 = 0.0045;
const LULL: Duration = Duration::from_secs(3);
const SETUP: Duration = Duration::from_secs(5);
/// After a failed connection the next utterances are not made to wait for another try.
const REST: Duration = Duration::from_secs(15);
const REST_QUOTA: Duration = Duration::from_secs(60);
/// Between two looks for an answer, and for anything else.
const POLL: Duration = Duration::from_millis(10);
const GLANCE: Duration = Duration::from_millis(250);

const RULES: &str = r#"You decide what a voice-controlled Windows computer does. A microphone hears a whole room; people speak {LANGUAGES}. For every utterance call exactly one function, at once. Never speak.
act: the person asks the computer, now, for simple things in its list. Put all of them in one call, in order. Only "stop", "ruko", "bas" said to you is action stop; stopping music is pause, and closing everything is ask. Never take an action that is only close to what was said: that is ask too.
ask: the person asks the computer for anything else, including questions to it: "kitne baje hain", "write a mail to Rahul", "what is on my screen", "can you see both my hands", "make it bigger", "play some lofi music", "pehla video chalao", "Rahul ko message likho, bhejna mat", "Downloads mein sabse nayi file kaunsi hai". Also when they correct what the computer just did: "no, the other one", "not that, the second one", "nahi, dusra wala", "I meant the blue one". The action play only goes on with what is already there.
ignore: everything else:
- what somebody did or will do: "maine kal Spotify khola tha", "usne tab band kar diya", "did you close Chrome?", "tumne band kiya kya"
- only what NOT to do: "Spotify mat kholna", "Chrome ko band mat karna", "don't close it"
- requests to people about things that are not on the computer: "khidki khol do, garmi hai", "darwaza band karo", "bring the tea"
- a lone "yes" or "no", talk between people, television, sounds.
A wrong action is worse than none: in doubt, ignore."#;
const ACTIONS: &[&str] = &["open_app", "open_website", "open_folder", "close_app", "switch_to", "minimize", "maximize", "volume_up", "volume_down", "volume_set", "mute", "unmute", "play", "pause", "next", "previous",
    "scroll_down", "scroll_up", "scroll_top", "scroll_bottom", "new_tab", "close_tab", "next_tab", "previous_tab", "go_to_tab", "back", "refresh", "screenshot", "copy", "paste", "save", "undo", "web_search", "stop"];

/// What a settings page shows. `seconds_sent` and `dollars` count from the start of the engine; `dollars` is what the tokens
/// that the service reports cost on the paid tier.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct CloudStatus { pub on: bool, pub allowed: bool, pub connected: bool, pub seconds_sent: f64, pub dollars: f64, pub answers: u64, pub fallbacks: u64, pub problem: Option<String> }

pub enum Order {
    Key(Option<String>, String),
    /// More of an utterance.
    Audio(u64, Vec<f32>),
    /// The voice paused: what does the service make of it? More audio may follow and be asked about again.
    Ask(u64),
    /// It is not for us after all.
    Drop(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// All words of the utterance so far.
    Heard(String),
    /// The answer to one `Ask`. Both empty: not meant for the computer.
    Wants(Vec<Wish>, Option<String>),
    /// All words, from a listener that does not judge what they mean.
    Said(String),
    /// There will be no answer.
    Lost,
}
type Tell = Box<dyn Fn(u64, News) + Send>;

/// A listener that the app runs itself, instead of Gemini.
pub type Ear = Box<dyn Fn(Order) + Send>;

#[derive(Default)]
struct Shared { status: Mutex<CloudStatus>, samples: AtomicU64, ear: Mutex<Option<Ear>>, /** What the user speaks besides English. */ language: Mutex<String> }

#[derive(Clone)]
pub struct Cloud { orders: Sender<Order>, shared: Arc<Shared> }

impl Cloud {
    /// `trouble` gets a sentence for the user at most once per key.
    pub fn start(tell: impl Fn(u64, News) + Send + 'static, trouble: impl Fn(String) + Send + 'static) -> anyhow::Result<Self> {
        let (orders, inbox) = channel();
        let shared = Arc::new(Shared::default());
        shared.status.lock().unwrap().allowed = true;
        let sh = shared.clone();
        thread::Builder::new().name("voice-cloud".into()).spawn(move || Worker { shared: sh, tell: Box::new(tell), trouble: Box::new(trouble), key: None, url: URL.into(), refused: false, rest: None, skip: None, line: None, turn: None }.run(&inbox))?;
        Ok(Self { orders, shared })
    }
    pub fn send(&self, o: Order) {
        if !matches!(o, Order::Key(..)) && let Some(ear) = &*self.shared.ear.lock().unwrap() { return ear(o) }
        if let Order::Key(key, _) = &o { let mut s = self.shared.status.lock().unwrap(); s.on = key.is_some(); s.problem = None }
        let _ = self.orders.send(o);
    }
    /// Counts from the next connection on, and a new key makes one.
    pub fn speaks(&self, language: &str) { *self.shared.language.lock().unwrap() = language.into() }
    pub fn set_ear(&self, ear: Option<Ear>) { *self.shared.ear.lock().unwrap() = ear }
    pub fn has_ear(&self) -> bool { self.usable() && self.shared.ear.lock().unwrap().is_some() }
    pub fn allow(&self, yes: bool) { self.shared.status.lock().unwrap().allowed = yes }
    pub fn usable(&self) -> bool { self.shared.usable() }
    pub fn status(&self) -> CloudStatus { CloudStatus { seconds_sent: self.shared.samples.load(SeqCst) as f64 / f64::from(RATE), ..self.shared.status.lock().unwrap().clone() } }
}
impl Shared { fn usable(&self) -> bool { let s = self.status.lock().unwrap(); s.allowed && (s.on || self.ear.lock().unwrap().is_some()) } }

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;
struct Line {
    ws: Socket,
    /// The same connection, to look for an answer without waiting. A short read timeout would not do: Windows adds half a second.
    tcp: TcpStream,
    /// The service asked us to leave.
    ending: bool,
    /// The history has made it expensive.
    full: bool,
}
/// The utterance that is being sent. `talking`: the service was told that somebody speaks. `asked`: an answer is due. `paused`: it was asked at least once.
struct Turn { utterance: u64, talking: bool, asked: bool, paused: bool, heard: String, sent: u64 }

enum Failure { /** Only a new key helps. */ Refused, Quota, Other(String) }
const BAD_KEY: &str = "Google does not accept this Gemini key, so Skyjet listens on this PC only.";
const QUOTA: &str = "The Gemini limit for this key is reached for now, so Skyjet listens on this PC.";
const AWAY: &str = "Gemini cannot be reached right now, so Skyjet listens on this PC.";
impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        match e {
            Error::Http(r) => refusal(r.status().as_u16(), &String::from_utf8_lossy(r.body().as_deref().unwrap_or_default())),
            e => Self::Other(e.to_string()),
        }
    }
}
/// The service's own words are only looked at, not passed on: they could contain part of the key.
fn refusal(code: u16, why: &str) -> Failure {
    let why = why.to_lowercase();
    if why.contains("api key") || why.contains("api_key") || [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN].iter().any(|s| s.as_u16() == code) { Failure::Refused }
    else if code == 429 || why.contains("quota") || why.contains("resource_exhausted") || why.contains("billing") { Failure::Quota }
    else { Failure::Other(format!("Gemini answered {code}")) }
}

struct Worker {
    shared: Arc<Shared>, tell: Tell, trouble: Box<dyn Fn(String) + Send>,
    key: Option<String>, url: String,
    refused: bool, rest: Option<Instant>,
    /// An utterance that lost its beginning; its rest alone would only mislead.
    skip: Option<u64>,
    line: Option<Line>, turn: Option<Turn>,
}

impl Worker {
    fn run(mut self, inbox: &Receiver<Order>) {
        let mut used = Instant::now();
        loop {
            let left = if self.line.is_none() { Duration::MAX } else if self.asked() { POLL } else { GLANCE };
            match inbox.recv_timeout(left) {
                Ok(o) => { if !matches!(o, Order::Key(..)) { used = Instant::now() } self.obey(o) }
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
            self.listen();
            if used.elapsed() > LULL && self.line.as_ref().is_some_and(|l| l.full) && !self.busy() {
                self.hang_up();
                // If this fails, the next utterance tries again and says so.
                if self.shared.usable() && let Ok(l) = self.connect() { self.line = Some(l); self.shared.status.lock().unwrap().connected = true }
            }
            if used.elapsed() > IDLE || self.line.as_ref().is_some_and(|l| l.ending) && !self.busy() { self.hang_up() }
        }
    }
    fn asked(&self) -> bool { self.turn.as_ref().is_some_and(|t| t.asked) }
    fn busy(&self) -> bool { self.turn.as_ref().is_some_and(|t| t.asked || t.talking) }

    fn obey(&mut self, o: Order) {
        match o {
            Order::Key(key, url) => { self.hang_up(); (self.key, self.url, self.refused, self.rest) = (key, url, false, None) }
            Order::Audio(u, pcm) => if let Err(f) = self.audio(u, &pcm) { self.fail(f); self.skip = Some(u) },
            Order::Ask(u) => {
                let Some(t) = self.turn.as_mut().filter(|t| t.utterance == u && t.talking && self.shared.usable()) else { return self.lost(u) };
                (t.talking, t.asked, t.paused) = (false, true, true);
                if let Err(f) = self.put(&json!({ "realtimeInput": { "activityEnd": {} } })) { self.fail(f) }
            }
            // What was sent cannot be taken back, only cut off.
            Order::Drop(u) => if self.turn.as_ref().is_some_and(|t| t.utterance == u) { self.cut(); self.skip = Some(u); self.hang_up() },
        }
    }

    fn audio(&mut self, u: u64, pcm: &[f32]) -> Result<(), Failure> {
        if self.skip == Some(u) { return Ok(()) }
        if !self.shared.usable() || self.refused { self.skip = Some(u); if self.busy() { self.cut(); self.hang_up() } return Ok(()) }
        if self.turn.as_ref().is_none_or(|t| t.utterance != u) {
            // The last one was broken off in the middle, or the history is long.
            if self.cut().is_some_and(|t| t.talking) || self.line.as_ref().is_some_and(|l| l.full) { self.hang_up() }
            if self.line.is_none() {
                if self.rest.is_some_and(|t| Instant::now() < t) { self.skip = Some(u); return Ok(()) }
                self.line = Some(self.connect()?);
                self.shared.status.lock().unwrap().connected = true;
            }
            self.turn = Some(Turn { utterance: u, talking: false, asked: false, paused: false, heard: String::new(), sent: 0 });
        }
        let t = self.turn.as_mut().unwrap();
        // Going on after a pause also calls back an answer that is still being made.
        if !t.talking { (t.talking, t.asked) = (true, false); self.put(&json!({ "realtimeInput": { "activityStart": {} } }))? }
        let bytes: Vec<u8> = pcm.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
        self.put(&json!({ "realtimeInput": { "audio": { "data": BASE64_STANDARD.encode(bytes), "mimeType": "audio/pcm;rate=16000" } } }))?;
        self.shared.samples.fetch_add(pcm.len() as u64, SeqCst);
        if let Some(t) = &mut self.turn { t.sent += pcm.len() as u64 }
        Ok(())
    }
    fn put(&mut self, v: &Value) -> Result<(), Failure> {
        let Some(l) = &mut self.line else { return Err(Failure::Other("no connection".into())) };
        Ok(l.ws.send(Message::text(v.to_string()))?)
    }

    fn connect(&self) -> Result<Line, Failure> {
        let other = |e: &dyn std::fmt::Display| Failure::Other(e.to_string());
        let mut request = self.url.as_str().into_client_request()?;
        let host = request.uri().host().unwrap_or_default().to_owned();
        let mut key = tungstenite::http::HeaderValue::from_str(self.key.as_deref().unwrap_or_default()).map_err(|_| Failure::Refused)?;
        key.set_sensitive(true);
        request.headers_mut().insert("x-goog-api-key", key);
        let port = request.uri().port_u16().unwrap_or(443);
        let address = (host.as_str(), port).to_socket_addrs().map_err(|e| other(&e))?.next().ok_or_else(|| other(&"no address"))?;
        let tcp = TcpStream::connect_timeout(&address, SETUP).map_err(|e| other(&e))?;
        tcp.set_nodelay(true).and_then(|()| tcp.set_read_timeout(Some(SETUP))).and_then(|()| tcp.set_write_timeout(Some(SETUP))).map_err(|e| other(&e))?;
        let same = tcp.try_clone().map_err(|e| other(&e))?;
        let (mut ws, _) = tungstenite::client_tls(request, tcp).map_err(|e| match e { tungstenite::HandshakeError::Failure(e) => e.into(), _ => other(&"the connection took too long") })?;
        ws.send(Message::text(setup(&self.shared.language.lock().unwrap()).to_string()))?;
        let start = Instant::now();
        while start.elapsed() < SETUP {
            if read(&mut ws)?.is_some_and(|v| !v["setupComplete"].is_null()) { return Ok(Line { ws, tcp: same, ending: false, full: false }) }
        }
        Err(other(&"the connection took too long"))
    }

    fn listen(&mut self) {
        while let Some(l) = &mut self.line {
            match l.look() {
                Ok(Some(v)) => self.hear(&v),
                Ok(None) => return,
                // Nobody waits, so nobody needs to know: the next utterance connects again.
                Err(_) if !self.busy() => self.hang_up(),
                Err(f) => self.fail(f),
            }
        }
    }
    fn hear(&mut self, v: &Value) {
        if !v["usageMetadata"].is_null() {
            let price = dollars(&v["usageMetadata"]);
            self.shared.status.lock().unwrap().dollars += price;
            if let Some(l) = &mut self.line { l.full |= price > FULL }
        }
        if !v["goAway"].is_null() && let Some(l) = &mut self.line { l.ending = true }
        // Words come after the end of the speech they belong to; earlier ones are left over from the turn before,
        // unless this one had a pause: then they are its first half.
        if let Some(w) = v["serverContent"]["inputTranscription"]["text"].as_str() && let Some(t) = self.turn.as_mut().filter(|t| !t.talking || t.paused) {
            t.heard += w;
            (self.tell)(t.utterance, News::Heard(t.heard.trim().to_owned()));
        }
        if let Some(calls) = v["toolCall"]["functionCalls"].as_array() {
            // Without an answer the service repeats all earlier calls together with the next one. SILENT: otherwise it thinks about
            // the answer too, which doubles the price.
            let done: Vec<Value> = calls.iter().map(|c| json!({ "id": c["id"], "name": c["name"], "response": { "result": "done" }, "scheduling": "SILENT" })).collect();
            if let Err(f) = self.put(&json!({ "toolResponse": { "functionResponses": done } })) { return self.fail(f) }
            if let Some(c) = calls.first() { self.answer(wants(c)) }
        } else if v["serverContent"]["turnComplete"] == true && v["serverContent"]["interrupted"] != true { self.answer(News::Wants(vec![], None)) }
    }
    /// Only the first answer to a question counts.
    fn answer(&mut self, news: News) {
        let Some(t) = self.turn.as_mut().filter(|t| t.asked) else { return };
        t.asked = false;
        let mut s = self.shared.status.lock().unwrap();
        (s.answers, s.problem) = (s.answers + 1, None);
        drop(s);
        (self.tell)(t.utterance, news);
    }

    fn lost(&self, u: u64) { self.shared.status.lock().unwrap().fallbacks += 1; (self.tell)(u, News::Lost) }
    /// Ends the turn. The bill for one that is broken off never arrives, so it is estimated: 32 tokens a second.
    fn cut(&mut self) -> Option<Turn> {
        let t = self.turn.take()?;
        if t.talking || t.asked { self.shared.status.lock().unwrap().dollars += t.sent as f64 / f64::from(RATE) * 32.0 * 3.0 / 1e6 }
        Some(t)
    }
    fn hang_up(&mut self) {
        self.shared.status.lock().unwrap().connected = false;
        if let Some(mut l) = self.line.take() { let _ = l.ws.close(None).and_then(|()| l.ws.flush()); }
        if let Some(t) = self.cut() {
            if t.talking { self.skip = Some(t.utterance) }
            if t.asked { self.lost(t.utterance) }
        }
    }
    fn fail(&mut self, f: Failure) {
        let (problem, rest) = match f {
            Failure::Refused => { if !std::mem::replace(&mut self.refused, true) { (self.trouble)(BAD_KEY.into()) } (BAD_KEY, REST) }
            Failure::Quota => (QUOTA, REST_QUOTA),
            Failure::Other(e) => { tracing::warn!("cloud listening: {e}"); (AWAY, REST) }
        };
        self.rest = Some(Instant::now() + rest);
        self.shared.status.lock().unwrap().problem = Some(problem.into());
        // Last, because whoever hears that the turn is lost may ask why.
        self.hang_up();
    }
}

fn setup(language: &str) -> Value {
    let (people, codes): (&str, &[&str]) = match language {
        "en" => ("English", &["en-US"]),
        "es" => ("English, Spanish or a mix", &["en-US", "es-ES"]),
        "fr" => ("English, French or a mix", &["en-US", "fr-FR"]),
        "de" => ("English, German or a mix", &["en-US", "de-DE"]),
        "it" => ("English, Italian or a mix", &["en-US", "it-IT"]),
        "pt" => ("English, Portuguese or a mix", &["en-US", "pt-BR"]),
        "nl" => ("English, Dutch or a mix", &["en-US", "nl-NL"]),
        "pl" => ("English, Polish or a mix", &["en-US", "pl-PL"]),
        "ru" => ("English, Russian or a mix", &["en-US", "ru-RU"]),
        "uk" => ("English, Ukrainian or a mix", &["en-US", "uk-UA"]),
        _ => ("English, Hindi or a mix", &["en-IN", "hi-IN"]),
    };
    let mut hears = json!({ "languageCodes": codes });
    if codes.contains(&"hi-IN") { hears["customVocabulary"] = json!(["ruko"]); }
    // BLOCKING: otherwise the service repeats a call up to ten times, also during the next utterance.
    let f = |name: &str, what: &str, properties: Value, required: Value| json!({ "name": name, "behavior": "BLOCKING", "description": what, "parameters": { "type": "OBJECT", "properties": properties, "required": required } });
    let target = json!({ "type": "STRING", "description": "App, website, folder, search words, percent or tab number, in English" });
    let list = json!({ "actions": { "type": "ARRAY", "items": { "type": "OBJECT", "properties": { "action": { "type": "STRING", "enum": ACTIONS }, "target": target }, "required": ["action"] } } });
    json!({ "setup": {
        "model": MODEL,
        "generationConfig": { "responseModalities": ["AUDIO"] },
        "systemInstruction": { "parts": [{ "text": RULES.replace("{LANGUAGES}", people) }] },
        "tools": [{ "functionDeclarations": [
            f("act", "Do simple things on the computer, at once.", list, json!(["actions"])),
            f("ask", "Hand a request to the assistant when act cannot do it.", json!({ "request": { "type": "STRING", "description": "The request in the user's own words" } }), json!(["request"])),
            f("ignore", "This was not a request to the computer.", json!({}), json!([])),
        ] }],
        // Without languages a first short word was heard as Korean. App names as vocabulary turned a "haan" into "Chrome" and
        // opened it; what leans towards this word is only stopped.
        "inputAudioTranscription": hears,
        "contextWindowCompression": { "slidingWindow": {} },
        "realtimeInputConfig": { "automaticActivityDetection": { "disabled": true } },
    } })
}

fn wants(call: &Value) -> News {
    let args = &call["args"];
    match call["name"].as_str() {
        // The target is often left out.
        Some("act") => News::Wants(args["actions"].as_array().into_iter().flatten().filter_map(|a| Some(Wish { action: a["action"].as_str()?.into(), target: a["target"].as_str().unwrap_or_default().into() })).collect(), None),
        Some("ask") => News::Wants(vec![], args["request"].as_str().filter(|r| !r.trim().is_empty()).map(String::from)),
        _ => News::Wants(vec![], None),
    }
}

/// Prices per million tokens from https://ai.google.dev/gemini-api/docs/pricing, December 2026. Whatever is not listed as audio
/// counts as text, and a discount for cached text is left out, so this is rather too high than too low.
fn dollars(usage: &Value) -> f64 {
    let n = |v: &Value| v.as_f64().unwrap_or(0.0);
    let audio = |list: &Value| list.as_array().into_iter().flatten().filter(|d| d["modality"] == "AUDIO").map(|d| n(&d["tokenCount"])).sum::<f64>();
    let (heard, said) = (audio(&usage["promptTokensDetails"]), audio(&usage["responseTokensDetails"]));
    let (prompt, reply) = (n(&usage["promptTokenCount"]) - heard, n(&usage["responseTokenCount"]) - said + n(&usage["thoughtsTokenCount"]));
    (heard * 3.0 + prompt.max(0.0) * 0.75 + said * 12.0 + reply.max(0.0) * 4.5) / 1e6
}

impl Line {
    fn look(&mut self) -> Result<Option<Value>, Failure> {
        let block = |yes: bool| self.tcp.set_nonblocking(!yes).map_err(|e| Failure::Other(e.to_string()));
        block(false)?;
        let v = read(&mut self.ws);
        block(true)?;
        v
    }
}

/// The next message, or `None` when nothing came in time.
fn read(ws: &mut Socket) -> Result<Option<Value>, Failure> {
    match ws.read() {
        Ok(Message::Close(f)) => Err(f.map_or(Failure::Other("the connection was closed".into()), |f| refusal(f.code.into(), &f.reason))),
        // The service sends its JSON as binary.
        Ok(m) => Ok(Some(serde_json::from_slice(&m.into_data()).unwrap_or_default())),
        Err(Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    struct Server { url: String, seen: Receiver<Value> }
    type Peer = WebSocket<TcpStream>;
    fn say(ws: &mut Peer, v: Value) { let _ = ws.send(Message::binary(v.to_string().into_bytes())); }
    fn hear(ws: &mut Peer) -> Option<Value> { loop { match ws.read() { Ok(Message::Text(t)) => return serde_json::from_str(&t).ok(), Ok(_) => {} Err(_) => return None } } }
    /// Stands in for Gemini. `turn` answers the n-th question of a connection; false hangs up. Says who connects in `seen`.
    fn server(turn: impl Fn(&mut Peer, usize) -> bool + Send + 'static) -> Server {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let (url, (tx, seen)) = (format!("ws://{}/v1", l.local_addr().unwrap()), channel());
        thread::spawn(move || for s in l.incoming() {
            let mut key = Value::Null;
            let look = |q: &tungstenite::handshake::server::Request, r| { key = json!(q.headers()["x-goog-api-key"].to_str().unwrap()); Ok(r) };
            let Ok(mut ws) = tungstenite::accept_hdr(s.unwrap(), look) else { continue };
            let _ = tx.send(json!({ "key": key }));
            let mut n = 0;
            while let Some(v) = hear(&mut ws) {
                let (first, end) = (!v["setup"].is_null(), !v["realtimeInput"]["activityEnd"].is_null());
                let _ = tx.send(v);
                if first { say(&mut ws, json!({ "setupComplete": {} })) }
                if end { n += 1; if !turn(&mut ws, n) { break } }
            }
        });
        Server { url, seen }
    }
    fn words(ws: &mut Peer, w: &str) { say(ws, json!({ "serverContent": { "inputTranscription": { "text": w } } })) }
    fn call(ws: &mut Peer, name: &str, args: Value) { say(ws, json!({ "toolCall": { "functionCalls": [{ "id": "c", "name": name, "args": args }] } })) }
    fn act(ws: &mut Peer, action: &str, target: &str) { call(ws, "act", json!({ "actions": [{ "action": action, "target": target }] })) }
    fn done(action: &str, target: &str) -> News { News::Wants(vec![Wish { action: action.into(), target: target.into() }], None) }

    fn client(url: &str) -> (Cloud, Receiver<(u64, News)>, Receiver<String>) {
        let ((a, news), (t, troubles)) = (channel(), channel());
        let c = Cloud::start(move |u, n| { let _ = a.send((u, n)); }, move |s| { let _ = t.send(s); }).unwrap();
        c.send(Order::Key(Some("secret".into()), url.into()));
        (c, news, troubles)
    }
    fn speak(c: &Cloud, u: u64) { for _ in 0..5 { c.send(Order::Audio(u, vec![0.1; 1600])) } c.send(Order::Ask(u)); }
    fn next<T>(r: &Receiver<T>) -> T { r.recv_timeout(Duration::from_secs(10)).unwrap() }

    #[test]
    fn it_is_told_what_the_user_speaks() {
        let told = |language| { let s = setup(language)["setup"].take(); (s["inputAudioTranscription"].clone(), s["systemInstruction"]["parts"][0]["text"].as_str().unwrap().contains("speak English, Spanish or a mix.")) };
        assert_eq!(told("es"), (json!({ "languageCodes": ["en-US", "es-ES"] }), true));
        assert_eq!(told("hi"), (json!({ "languageCodes": ["en-IN", "hi-IN"], "customVocabulary": ["ruko"] }), false));
    }
    #[test]
    fn a_turn_gives_its_words_and_what_is_wanted() {
        let s = server(|ws, _| { words(ws, "क्रोम "); words(ws, "खोलो"); act(ws, "open_app", "Chrome"); say(ws, json!({ "usageMetadata": { "promptTokenCount": 1_000_100, "responseTokenCount": 0, "promptTokensDetails": [{ "modality": "AUDIO", "tokenCount": 100 }] } })); true });
        let (c, news, _) = client(&s.url);
        speak(&c, 7);
        assert_eq!([next(&news), next(&news), next(&news)], [(7, News::Heard("क्रोम".into())), (7, News::Heard("क्रोम खोलो".into())), (7, done("open_app", "Chrome"))]);
        thread::sleep(Duration::from_millis(400));
        let sent: Vec<Value> = s.seen.try_iter().collect();
        assert_eq!(sent[0]["key"], "secret");
        assert_eq!(sent[1]["setup"]["realtimeInputConfig"]["automaticActivityDetection"]["disabled"], true);
        assert!(!sent[2]["realtimeInput"]["activityStart"].is_null());
        let bytes: usize = sent.iter().filter_map(|v| v["realtimeInput"]["audio"]["data"].as_str()).map(|a| BASE64_STANDARD.decode(a).unwrap().len()).sum();
        assert_eq!(bytes, 16_000, "half a second of 16 bit");
        assert_eq!(sent.last().unwrap()["toolResponse"]["functionResponses"][0]["id"], "c", "every call is answered");
        let st = c.status();
        assert!((st.seconds_sent - 0.5).abs() < 1e-6 && st.answers == 1 && st.connected && (st.dollars - 0.7503).abs() < 1e-6, "{st:?}");
    }
    #[test]
    fn a_wish_without_a_target_counts_too() {
        let c = |args| wants(&json!({ "name": "act", "args": args }));
        assert_eq!(c(json!({ "actions": [{ "action": "mute" }, { "target": "x" }, { "action": "volume_set", "target": "30" }] })), News::Wants(vec![Wish { action: "mute".into(), target: String::new() }, Wish { action: "volume_set".into(), target: "30".into() }], None));
        assert_eq!((c(json!({})), wants(&json!({ "name": "ask", "args": { "request": " " } }))), (News::Wants(vec![], None), News::Wants(vec![], None)));
    }
    #[test]
    fn a_repeated_call_counts_once_and_never_for_the_next_turn() {
        let s = server(|ws, n| { if n == 1 { act(ws, "volume_down", ""); act(ws, "volume_down", ""); act(ws, "volume_down", "") } else { call(ws, "ignore", json!({})) } true });
        let (c, news, _) = client(&s.url);
        speak(&c, 1);
        assert_eq!(next(&news), (1, done("volume_down", "")));
        thread::sleep(Duration::from_millis(300));
        speak(&c, 2);
        assert_eq!(next(&news), (2, News::Wants(vec![], None)));
        assert!(news.recv_timeout(Duration::from_millis(300)).is_err());
    }
    #[test]
    fn going_on_after_a_pause_asks_again_and_keeps_the_words() {
        let s = server(|ws, n| { if n == 1 { words(ws, "open Chrome"); act(ws, "open_app", "Chrome") } else { words(ws, " and mail Rahul"); call(ws, "ask", json!({ "request": "mail Rahul" })) } true });
        let (c, news, _) = client(&s.url);
        speak(&c, 1);
        assert_eq!([next(&news).1, next(&news).1], [News::Heard("open Chrome".into()), done("open_app", "Chrome")]);
        speak(&c, 1);
        assert_eq!([next(&news).1, next(&news).1], [News::Heard("open Chrome and mail Rahul".into()), News::Wants(vec![], Some("mail Rahul".into()))]);
    }
    #[test]
    fn words_that_come_after_the_user_went_on_are_kept_and_a_broken_turn_is_counted() {
        let s = server(|ws, n| { if n == 1 { thread::sleep(Duration::from_millis(300)); words(ws, "write a mail to Rahul") } else { words(ws, " that I am late"); call(ws, "ask", json!({ "request": "x" })) } true });
        let (c, news, _) = client(&s.url);
        speak(&c, 1);
        speak(&c, 1);
        let heard: Vec<News> = (0..2).map(|_| next(&news).1).collect();
        assert_eq!(heard[1], News::Heard("write a mail to Rahul that I am late".into()));
        next(&news);
        let before = c.status().dollars;
        c.send(Order::Audio(2, vec![0.1; 16_000]));
        c.send(Order::Drop(2));
        thread::sleep(Duration::from_millis(400));
        assert!((c.status().dollars - before - 0.000_096).abs() < 1e-7);
    }
    #[test]
    fn a_turn_that_ends_without_a_call_wants_nothing() {
        let s = server(|ws, _| { say(ws, json!({ "serverContent": { "interrupted": true, "turnComplete": true } })); say(ws, json!({ "serverContent": { "turnComplete": true } })); true });
        let (c, news, _) = client(&s.url);
        speak(&c, 1);
        assert_eq!(next(&news), (1, News::Wants(vec![], None)));
        assert_eq!(c.status().answers, 1);
    }
    #[test]
    fn looking_for_answers_costs_no_time() {
        let s = server(|ws, _| { act(ws, "next", ""); true });
        let (c, news, _) = client(&s.url);
        speak(&c, 1);
        next(&news);
        let start = Instant::now();
        for u in 2..12 { speak(&c, u); next(&news); }
        assert!(start.elapsed() < Duration::from_secs(1), "{:?} for ten turns", start.elapsed());
    }
    #[test]
    fn a_bad_key_is_said_once_and_never_shown() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/", l.local_addr().unwrap());
        thread::spawn(move || for s in l.incoming() {
            use std::io::{Read, Write};
            let mut s = s.unwrap();
            let _ = s.read(&mut [0; 2048]);
            let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 31\r\n\r\nAPI key not valid: key is secret");
        });
        let (c, news, troubles) = client(&url);
        for u in 1..=3 { speak(&c, u); assert_eq!(next(&news), (u, News::Lost)); }
        assert_eq!(next(&troubles), BAD_KEY);
        assert!(troubles.try_recv().is_err(), "said once");
        assert!(!format!("{:?}", c.status()).contains("secret") && c.status().seconds_sent == 0.0);
        let s = server(|ws, _| { act(ws, "next", ""); true });
        c.send(Order::Key(Some("better".into()), s.url.clone()));
        speak(&c, 4);
        assert_eq!((next(&news), c.status().problem), ((4, done("next", "")), None));
    }
    #[test]
    fn a_used_up_limit_is_a_problem_but_no_alarm() {
        use tungstenite::protocol::{CloseFrame, frame::coding::CloseCode};
        let s = server(|ws, _| { let _ = ws.close(Some(CloseFrame { code: CloseCode::Error, reason: "You exceeded your current quota".into() })); let _ = ws.flush(); true });
        let (c, news, troubles) = client(&s.url);
        speak(&c, 1);
        assert_eq!(next(&news), (1, News::Lost));
        assert_eq!(c.status().problem.as_deref(), Some(QUOTA));
        assert!(troubles.try_recv().is_err());
        assert!(matches!(refusal(1008, "API key not valid. Please pass a valid API key."), Failure::Refused) && matches!(refusal(1011, "Internal error"), Failure::Other(_)));
    }
    #[test]
    fn a_dropped_connection_gives_the_turn_back_at_once() {
        let s = server(|_, _| false);
        let (c, news, troubles) = client(&s.url);
        let start = Instant::now();
        speak(&c, 1);
        assert_eq!(next(&news), (1, News::Lost));
        // Resting now: no second attempt that somebody would wait for.
        speak(&c, 2);
        assert_eq!(next(&news), (2, News::Lost));
        assert!(start.elapsed() < Duration::from_secs(5) && c.status().problem.is_some() && !c.status().connected);
        assert!(troubles.try_recv().is_err(), "a lost network is not an error to interrupt for");
    }
    #[test]
    fn a_connection_that_ended_between_two_turns_is_opened_again() {
        let s = server(|ws, _| { act(ws, "next", ""); false });
        let (c, news, _) = client(&s.url);
        speak(&c, 1);
        assert_eq!(next(&news), (1, done("next", "")));
        thread::sleep(Duration::from_millis(600));
        speak(&c, 2);
        assert_eq!((next(&news), c.status().problem), ((2, done("next", "")), None));
    }
    #[test]
    fn an_expensive_conversation_is_replaced_before_the_next_utterance() {
        let s = server(|ws, n| { act(ws, "next", ""); say(ws, json!({ "serverContent": { "turnComplete": true }, "usageMetadata": { "promptTokenCount": if n == 2 { 7_000 } else { 3_000 } } })); true });
        let (c, news, _) = client(&s.url);
        let keys = |s: &Server| s.seen.try_iter().filter(|v| !v["key"].is_null()).count();
        for u in 1..=2 { speak(&c, u); next(&news); thread::sleep(Duration::from_millis(400)) }
        assert_eq!(keys(&s), 1);
        speak(&c, 3);
        assert_eq!(next(&news), (3, done("next", "")));
        assert_eq!(keys(&s), 1, "a new one for the next utterance");
        thread::sleep(Duration::from_millis(400));
        speak(&c, 4);
        next(&news);
        thread::sleep(LULL + Duration::from_millis(900));
        assert!(keys(&s) == 1 && c.status().connected, "and in advance when it is quiet");
        assert!((c.status().dollars - 0.015).abs() < 1e-9);
    }
    #[test]
    fn nothing_more_is_sent_once_it_is_forbidden() {
        let s = server(|ws, _| { act(ws, "next", ""); true });
        let (c, news, _) = client(&s.url);
        c.send(Order::Audio(1, vec![0.1; 1600]));
        while c.status().seconds_sent == 0.0 { thread::sleep(Duration::from_millis(5)) }
        c.allow(false);
        speak(&c, 1);
        assert_eq!(next(&news), (1, News::Lost));
        assert_eq!(c.status().seconds_sent, 0.1);
        assert!(s.seen.try_iter().all(|v| v["realtimeInput"]["activityEnd"].is_null()), "the beginning is not asked about");
        c.allow(true);
        speak(&c, 2);
        assert_eq!(next(&news), (2, done("next", "")));
    }
}
