//! Gemini, Grok and models on this PC, which all speak the same "chat completions" language. Skyjet itself keeps the
//! conversation and runs the tools, behind the same gate as for every other AI.
use crate::agent::{Agent, Event, Launch};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::sync::{Arc, OnceLock, atomic::{AtomicBool, AtomicU64, Ordering::SeqCst}, mpsc};
use std::time::Duration;

const GEMINI: &str = "https://generativelanguage.googleapis.com/v1beta/openai";
const GROK: &str = "https://api.x.ai/v1";
const OLLAMA: &str = "http://127.0.0.1:11434";
const LM_STUDIO: &str = "http://127.0.0.1:1234";
/// Requests in one turn. A small model can go round in circles, and with a key every round costs money.
const STEPS: usize = 80;
/// What an Ollama model reads at once. Its own default is less than Skyjet's instructions need.
const LOCAL_CONTEXT: u64 = 16_384;

/// Counts the emergency stops, so that every conversation ends without anyone taking a lock.
static STOPS: AtomicU64 = AtomicU64::new(0);
pub fn stop_all() { STOPS.fetch_add(1, SeqCst); }

/// Where to send the conversation.
pub struct Service { base: String, key: Option<String>, model: String, sees: bool, effort: Option<&'static str> }

fn http() -> &'static reqwest::Client {
    static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
    // A redirect would carry the key and the screen to another address.
    HTTP.get_or_init(|| reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(5)).build().expect("the TLS library of Windows"))
}
fn wait<T>(f: impl Future<Output = T>) -> Result<T> { Ok(tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(f)) }
fn request(url: String, key: Option<&str>, body: Option<&Value>) -> reqwest::RequestBuilder {
    let r = match body { Some(b) => http().post(url).header("content-type", "application/json").body(b.to_string()), None => http().get(url) };
    match key { Some(k) => r.bearer_auth(k), None => r }
}
/// On a thread of its own, because the interface asks from inside another runtime.
fn ask(url: String, key: Option<&str>, body: Option<Value>, seconds: u64) -> Result<Value> {
    std::thread::scope(|s| s.spawn(|| wait(async {
        let r = request(url, key, body.as_ref()).timeout(Duration::from_secs(seconds)).send().await?.error_for_status()?;
        Ok(serde_json::from_slice(&r.bytes().await?)?)
    })?).join().map_err(|_| anyhow!("the request failed"))?)
}

/// `[address, model, whether it can see pictures]` of the models that run on this PC and can use tools.
fn local_models() -> Vec<(&'static str, String, bool)> {
    let mut all = vec![];
    if let Ok(v) = ask(format!("{OLLAMA}/api/tags"), None, None, 2) {
        for name in v["models"].as_array().into_iter().flatten().filter_map(|m| m["name"].as_str())
            // Ollama also lists models that run on its own servers.
            .filter(|n| !n.starts_with("skyjet-") && !n.ends_with("cloud")) {
            let can = ask(format!("{OLLAMA}/api/show"), None, Some(json!({"model": name})), 5).unwrap_or_default()["capabilities"].take();
            let has = |c: &str| can.as_array().is_some_and(|a| a.iter().any(|x| x == c));
            if has("tools") { all.push((OLLAMA, name.to_owned(), has("vision"))); }
        }
    }
    if let Ok(v) = ask(format!("{LM_STUDIO}/api/v0/models"), None, None, 2) {
        all.extend(v["data"].as_array().into_iter().flatten().filter(|m| matches!(m["type"].as_str(), Some("llm" | "vlm")))
            .filter_map(|m| Some((LM_STUDIO, m["id"].as_str()?.to_owned(), m["type"] == "vlm"))));
    }
    all
}
/// Whether a program for local models answers.
pub fn local_runs() -> bool { [format!("{OLLAMA}/api/version"), format!("{LM_STUDIO}/api/v0/models")].into_iter().any(|u| ask(u, None, None, 2).is_ok()) }

/// Id and name of the models to choose from.
pub fn models(provider: &str, key: Option<String>) -> Vec<[String; 2]> {
    let of = |base: &str, brand: &str| ask(format!("{base}/models"), key.as_deref(), None, 10).map(|v| listed(&v, brand)).unwrap_or_default();
    match provider {
        "gemini" => of(GEMINI, "gemini"),
        "grok" => of(GROK, "grok"),
        _ => local_models().into_iter().map(|(_, m, _)| [m.clone(), m]).collect(),
    }
}
/// Those that talk; services also list ones for pictures, sound and search.
fn listed(v: &Value, brand: &str) -> Vec<[String; 2]> {
    let other = ["embed", "image", "imagine", "tts", "audio", "voice", "live", "video", "robotics"];
    v["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str()).map(|id| id.trim_start_matches("models/"))
        .filter(|id| id.contains(brand) && !other.iter().any(|o| id.contains(o))).map(|id| [id.to_owned(), id.to_owned()]).collect()
}

/// `model` empty: the usual one.
pub fn service(provider: &str, model: &str, key: Option<String>) -> Result<Service> {
    let or = |usual: &str| if model.is_empty() { usual.to_owned() } else { model.to_owned() };
    Ok(match provider {
        "gemini" => Service { base: GEMINI.into(), key, model: or("gemini-flash-latest"), sees: true, effort: Some("low") },
        "grok" => Service { base: GROK.into(), key, model: or("grok-4.7"), sees: true, effort: None },
        _ => {
            let (server, mut name, sees) = local_models().into_iter().find(|m| model.is_empty() || m.1 == model)
                .context("No model that can use tools is running on this PC. Open Settings, AI")?;
            if server == OLLAMA {
                // Only a model of its own can carry the size. It shares the files of the first, so it takes no space.
                let own = format!("skyjet-{}", name.replace('/', "-"));
                ask(format!("{OLLAMA}/api/create"), None, Some(json!({"model": own, "from": name, "parameters": {"num_ctx": LOCAL_CONTEXT}, "stream": false})), 60).context("Ollama could not prepare the model")?;
                name = own;
            }
            Service { base: format!("{server}/v1"), key: None, model: name, sees, effort: None }
        }
    })
}

type Call = Box<dyn Fn(&str, Value) -> Result<Vec<Value>> + Send>;
#[derive(Default)]
struct Shared { stop: AtomicBool, dead: AtomicBool, size: AtomicU64, born: u64 }
impl Shared {
    fn over(&self) -> bool { self.dead.load(SeqCst) || STOPS.load(SeqCst) != self.born }
    fn stopped(&self) -> bool { self.stop.load(SeqCst) || self.over() }
    async fn until_stopped(&self) { while !self.stopped() { tokio::time::sleep(Duration::from_millis(30)).await } }
}
pub struct Session { say: mpsc::Sender<String>, shared: Arc<Shared> }

impl Session {
    /// `tools` as MCP describes them; `call` runs one.
    pub fn start(l: Launch, s: Service, tools: Vec<Value>, call: Call, on: impl Fn(Event) + Send + 'static) -> Result<Arc<Self>> {
        let (say, heard) = mpsc::channel::<String>();
        let shared = Arc::new(Shared { born: STOPS.load(SeqCst), ..Shared::default() });
        let (sh, system) = (shared.clone(), json!({"role": "system", "content": l.system}));
        let tools: Vec<Value> = tools.iter().map(|t| json!({"type": "function", "function": {"name": t["name"], "description": t["description"], "parameters": t["inputSchema"]}})).collect();
        std::thread::Builder::new().name("chat".into()).spawn(move || {
            let mut talk = Talk { s, tools, call, on, shared: sh, heard, history: vec![system] };
            while let Ok(first) = talk.heard.recv() {
                let before = talk.history.len();
                let r = talk.turn(first);
                // What a service refused once, it would refuse again with every later request.
                if r.is_err() { talk.history.truncate(before); }
                (talk.on)(Event::TurnDone(r.map_err(|e| format!("{e:#}"))));
                if talk.shared.over() { return; }
            }
        })?;
        Ok(Arc::new(Self { say, shared }))
    }
}
impl Agent for Session {
    fn size(&self) -> u64 { self.shared.size.load(SeqCst) }
    fn send(&self, text: &str) -> Result<()> {
        self.shared.stop.store(false, SeqCst);
        self.say.send(text.into()).context("the conversation has ended")
    }
    fn interrupt(&self) -> Result<()> { self.shared.stop.store(true, SeqCst); Ok(()) }
    fn alive(&self) -> bool { !self.shared.over() }
    fn kill(&self) { self.shared.dead.store(true, SeqCst); }
}

struct Talk<F: Fn(Event)> { s: Service, tools: Vec<Value>, call: Call, on: F, shared: Arc<Shared>, heard: mpsc::Receiver<String>, history: Vec<Value> }
impl<F: Fn(Event)> Talk<F> {
    fn turn(&mut self, first: String) -> Result<()> {
        // Old pictures show a screen that is long gone, and each one is read again at every step.
        for m in &mut self.history { if m["content"].is_array() { m["content"] = "(an earlier picture)".into(); } }
        self.history.push(json!({"role": "user", "content": first}));
        for _ in 0..STEPS {
            // What the user added meanwhile.
            while let Ok(more) = self.heard.try_recv() { self.history.push(json!({"role": "user", "content": more})); }
            let Some((text, calls)) = self.answer()? else { return Ok(()) };
            let mut said = json!({"role": "assistant", "content": text});
            if !calls.is_empty() { said["tool_calls"] = calls.clone().into(); }
            self.history.push(said);
            if !text.is_empty() { (self.on)(Event::Text(text)); }
            if calls.is_empty() {
                match self.heard.try_recv() { Ok(more) => { self.history.push(json!({"role": "user", "content": more})); continue } Err(_) => return Ok(()) }
            }
            let mut seen = vec![];
            for c in &calls {
                let parts = if self.shared.stopped() { Err(anyhow!("stopped by the user")) } else {
                    let f = &c["function"];
                    let args = f["arguments"].as_str().filter(|a| !a.trim().is_empty()).unwrap_or("{}");
                    serde_json::from_str(args).context("the arguments are not valid JSON").and_then(|a| (self.call)(f["name"].as_str().unwrap_or_default(), a))
                };
                let mut out = String::new();
                for p in parts.unwrap_or_else(|e| vec![json!({"text": format!("Error: {e:#}")})]) {
                    match (p["type"] == "image", self.s.sees) {
                        (true, true) => seen.push(json!({"type": "image_url", "image_url": {"url": format!("data:{};base64,{}", p["mimeType"].as_str().unwrap_or("image/jpeg"), p["data"].as_str().unwrap_or_default())}})),
                        (true, false) => out += "(You cannot see pictures. Use inspect or read.)\n",
                        _ => { out += p["text"].as_str().unwrap_or_default(); out.push('\n'); }
                    }
                }
                self.history.push(json!({"role": "tool", "tool_call_id": c["id"], "content": out.trim_end()}));
            }
            // A tool's answer is text only, so its pictures follow it.
            if !seen.is_empty() { seen.insert(0, json!({"type": "text", "text": "The picture from that tool:"})); self.history.push(json!({"role": "user", "content": seen})); }
            if self.shared.stopped() { return Ok(()); }
        }
        bail!("this took too many steps, so it was stopped")
    }

    /// One answer: its text and the tools it wants. `None` when the user stopped it.
    fn answer(&self) -> Result<Option<(String, Vec<Value>)>> {
        let mut body = json!({"model": self.s.model, "messages": self.history, "stream": true, "stream_options": {"include_usage": true}});
        if !self.tools.is_empty() { body["tools"] = json!(self.tools); }
        if let Some(e) = self.s.effort { body["reasoning_effort"] = e.into(); }
        wait(async { tokio::select! { r = self.stream(&body) => r.map(Some), () = self.shared.until_stopped() => Ok(None) } })?
    }
    async fn stream(&self, body: &Value) -> Result<(String, Vec<Value>)> {
        let mut tries = 0;
        let mut r = loop {
            tries += 1;
            let r = request(format!("{}/chat/completions", self.s.base), self.s.key.as_deref(), Some(body)).send().await;
            let why = match r {
                Ok(r) if r.status().is_success() => break r,
                Ok(r) => {
                    let (code, text) = (r.status().as_u16(), r.text().await.unwrap_or_default());
                    let why = refusal(code, &text);
                    if code != 429 && code < 500 { bail!(why); }
                    why
                }
                Err(e) if e.is_connect() => "it cannot be reached".into(),
                Err(e) => format!("{}", e.without_url()),
            };
            if tries == 4 { bail!(why); }
            if tries == 2 { (self.on)(Event::Waiting(format!("No answer yet: {why}. Trying again…"))); }
            tokio::time::sleep(Duration::from_secs(1 << (tries - 1))).await;
        };
        let (mut text, mut calls, mut rest) = (String::new(), vec![], vec![]);
        // A model on this PC may need minutes before its first word.
        while let Some(part) = tokio::time::timeout(Duration::from_secs(300), r.chunk()).await.context("it stopped answering")?.map_err(|e| e.without_url())? {
            rest.extend_from_slice(&part);
            while let Some(end) = rest.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = rest.drain(..=end).collect();
                let Some(v) = line.strip_prefix(b"data:").and_then(|l| serde_json::from_slice::<Value>(l).ok()) else { continue };
                if let Some(m) = v["error"]["message"].as_str() { bail!("{m}"); }
                if let Some(n) = v["usage"]["prompt_tokens"].as_u64() {
                    tracing::info!("chat step: input {n}, cached {}, output {}", v["usage"]["prompt_tokens_details"]["cached_tokens"], v["usage"]["completion_tokens"]);
                    // Counted so that a local model gets a new conversation before its small memory is full.
                    self.shared.size.store(if self.s.key.is_none() { n * 5 } else { n }, SeqCst);
                }
                let d = &v["choices"][0]["delta"];
                if let Some(t) = d["content"].as_str().filter(|t| !t.is_empty()) { text += t; (self.on)(Event::TextDelta(t.into())); }
                for c in d["tool_calls"].as_array().into_iter().flatten() { add(&mut calls, c); }
            }
        }
        for c in &mut calls { c.as_object_mut().unwrap().remove("index"); }
        Ok((text, calls))
    }
}

fn refusal(code: u16, text: &str) -> String {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    // Google wraps it in a list.
    let e = if v.is_array() { &v[0]["error"] } else { &v["error"] };
    let m = e["message"].as_str().or(e.as_str()).unwrap_or_default().trim().to_owned();
    match code { 401 => "the key was not accepted. Open Settings, AI".into(), _ if m.is_empty() => format!("error {code}"), _ => m }
}

/// Adds a piece of a tool call. Everything a service sends along has to go back to it unchanged, such as Gemini's signatures.
fn add(calls: &mut Vec<Value>, piece: &Value) {
    let id = piece["id"].as_str().unwrap_or_default();
    // Some give every call the number 0, others repeat the id with every piece.
    let at = if id.is_empty() { calls.iter().rposition(|c| c["index"] == piece["index"]) } else { calls.iter().position(|c| c["id"] == id) };
    let Some(c) = at.map(|i| &mut calls[i]) else {
        let mut c = piece.clone();
        if id.is_empty() { c["id"] = format!("call_{}", calls.len()).into(); }
        c["type"] = "function".into();
        if !c["function"]["arguments"].is_string() { c["function"]["arguments"] = "".into(); }
        calls.push(c);
        return;
    };
    for (k, v) in piece.as_object().into_iter().flatten().filter(|(k, v)| !matches!(k.as_str(), "id" | "index" | "type" | "function") && !v.is_null()) { c[k] = v.clone(); }
    let more = piece["function"]["arguments"].as_str().unwrap_or_default();
    c["function"]["arguments"] = (c["function"]["arguments"].as_str().unwrap_or_default().to_owned() + more).into();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::Mutex;

    /// Answers each request with the next of `replies`, and hands over what was asked.
    fn server(replies: Vec<(u16, String)>) -> (String, mpsc::Receiver<Value>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (base, (tx, rx)) = (format!("http://{}/v1", l.local_addr().unwrap()), mpsc::channel());
        std::thread::spawn(move || for (code, reply) in replies {
            let (mut c, mut got) = (l.accept().unwrap().0, vec![]);
            let body = loop {
                let mut b = [0; 4096];
                let n = c.read(&mut b).unwrap();
                got.extend_from_slice(&b[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
                let size: usize = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse().ok()).unwrap();
                if body.len() >= size { break body.to_owned(); }
            };
            tx.send(serde_json::from_str(&body).unwrap()).unwrap();
            write!(c, "HTTP/1.1 {code} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len()).unwrap();
        });
        (base, rx)
    }
    fn stream(deltas: &[Value]) -> (u16, String) { (200, deltas.iter().map(|d| format!("data: {}\n\n", json!({"choices": [{"delta": d}]}))).collect::<String>() + "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":70}}\n\ndata: [DONE]\n\n") }
    type Did = Arc<Mutex<Vec<(String, Value)>>>;
    fn start(base: String, sees: bool) -> (Arc<Session>, mpsc::Receiver<Event>, Did) {
        let ((tx, rx), did) = (mpsc::channel(), Did::default());
        let d = did.clone();
        let l = Launch { system: "S".into(), model: "", effort: "low", api_key: None, pipe: "", token: "", tools: true, data: std::path::Path::new("") };
        let call = move |n: &str, a: Value| { d.lock().unwrap().push((n.into(), a)); if n == "bad" { bail!("no such window") } Ok(vec![json!({"type": "text", "text": "ok"}), json!({"type": "image", "data": "QUJD", "mimeType": "image/jpeg"})]) };
        let s = Service { base, key: Some("k".into()), model: "m".into(), sees, effort: None };
        (Session::start(l, s, vec![json!({"name": "act", "description": "d", "inputSchema": {"type": "object"}})], Box::new(call), move |e| { let _ = tx.send(e); }).unwrap(), rx, did)
    }
    fn end(rx: &mpsc::Receiver<Event>) -> (String, Result<(), String>) {
        let mut said = String::new();
        loop { match rx.recv_timeout(Duration::from_secs(20)).unwrap() { Event::Text(t) => said += &t, Event::TurnDone(r) => return (said, r), _ => {} } }
    }

    #[test]
    fn runs_the_tools_it_asks_for_and_sends_everything_back() {
        let sig = json!({"google": {"thought_signature": "abc"}});
        let (base, asked) = server(vec![
            stream(&[json!({"tool_calls": [{"index": 0, "id": "a", "extra_content": sig, "function": {"name": "act", "arguments": "{\"x\":"}}]}), json!({"tool_calls": [{"index": 0, "function": {"arguments": "1}"}}]}),
                // A second call under the same number, as Gemini once sent them.
                json!({"tool_calls": [{"index": 0, "id": "b", "function": {"name": "bad", "arguments": "{}"}}]})]),
            stream(&[json!({"content": "Do"}), json!({"content": "ne."})]), stream(&[json!({"content": "Hi"})])]);
        let (s, rx, did) = start(base, true);
        s.send("go").unwrap();
        assert_eq!(end(&rx), ("Done.".into(), Ok(())));
        assert_eq!(*did.lock().unwrap(), [("act".into(), json!({"x": 1})), ("bad".into(), json!({}))]);
        assert_eq!(asked.recv().unwrap()["tools"][0]["function"]["name"], "act");
        let m = asked.recv().unwrap()["messages"].take();
        assert_eq!(m[2]["tool_calls"][0], json!({"id": "a", "type": "function", "extra_content": sig, "function": {"name": "act", "arguments": "{\"x\":1}"}}));
        assert_eq!((&m[3]["tool_call_id"], &m[3]["content"], &m[4]["content"]), (&json!("a"), &json!("ok"), &json!("Error: no such window")));
        assert_eq!(m[5]["content"][1]["image_url"]["url"], "data:image/jpeg;base64,QUJD");
        assert_eq!(s.size(), 70);
        s.send("and?").unwrap();
        assert_eq!(end(&rx).0, "Hi");
        assert_eq!(asked.recv().unwrap()["messages"][5]["content"], "(an earlier picture)");
    }
    #[test]
    fn a_refusal_is_told_and_forgotten() {
        let (base, asked) = server(vec![(400, r#"[{"error":{"message":"Bad thing"}}]"#.into()), (401, String::new()), stream(&[json!({"content": "Hi"})])]);
        let (s, rx, _) = start(base, false);
        for want in [Err("Bad thing".to_owned()), Err("the key was not accepted. Open Settings, AI".to_owned()), Ok(())] { s.send("go").unwrap(); assert_eq!(end(&rx).1, want); }
        assert_eq!(asked.iter().last().unwrap()["messages"].as_array().unwrap().len(), 2, "only the instructions and the new request");
    }
    #[test]
    fn a_stop_ends_the_turn_at_once() {
        // It takes the request and never answers.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (s, rx, _) = start(format!("http://{}", l.local_addr().unwrap()), false);
        s.send("go").unwrap();
        std::thread::sleep(Duration::from_millis(100));
        s.interrupt().unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(2)), Ok(Event::TurnDone(Ok(())))));
        assert!(s.alive());
        s.kill();
        assert!(!s.alive());
    }
    #[test]
    fn lists_only_models_that_talk() {
        let v = json!({"data": [{"id": "models/gemini-3.8-flash"}, {"id": "models/gemini-3-pro-image"}, {"id": "models/gemini-embedding-2"}, {"id": "models/veo-4"}]});
        assert_eq!(listed(&v, "gemini"), [["gemini-3.8-flash", "gemini-3.8-flash"]]);
    }
}
