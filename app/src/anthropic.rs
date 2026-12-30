//! Talks to the Anthropic API with the user's own key: one connection and one conversation, tools run in this process.
//! Neither the key nor anything the user says or sees is logged.
use crate::agent::{Agent, Event, Launch, Usage};
use anyhow::{Context, Result, anyhow};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde_json::{Value, json};
use std::sync::{Arc, atomic::{AtomicBool, Ordering::SeqCst}};
use std::time::Duration;
use tokio::{sync::{RwLock, mpsc}, task::JoinHandle, time::{sleep, timeout}};

pub const URL: &str = "https://api.anthropic.com";
/// Screenshots kept before old ones are dropped between requests. Each step sends the whole conversation again.
const SHOTS: usize = 6;
/// A conversation this long, in tokens, ends with the request that got it there: every step sends all of it,
/// and Haiku costs five times as much beyond 100 000.
const FULL: f64 = 80_000.0;

type Tool = Arc<dyn Fn(&str, Value) -> Result<Vec<Value>> + Send + Sync>;
type On = Box<dyn Fn(Event) + Send>;
enum Cmd { Say(String), Stop, Kill }

pub struct Session { tx: mpsc::UnboundedSender<Cmd>, dead: Arc<AtomicBool> }

impl Session {
    pub fn start(l: Launch, url: &str, tool: Tool, on: impl Fn(Event) + Send + 'static) -> Result<Arc<Self>> {
        let mut key = reqwest::header::HeaderValue::from_str(&l.api_key.context("the Anthropic key is missing")?).map_err(|_| anyhow!("the saved Anthropic key contains characters a key cannot have"))?;
        key.set_sensitive(true);
        let headers = [("x-api-key", key), ("anthropic-version", "2023-06-01".parse()?), ("anthropic-beta", "context-management-2025-06-27".parse()?), ("content-type", "application/json".parse()?)];
        let http = Client::builder()
            .default_headers(headers.into_iter().map(|(k, v)| (reqwest::header::HeaderName::from_static(k), v)).collect())
            // A redirect would carry the key to another address.
            .redirect(reqwest::redirect::Policy::none())
            .https_only(url == URL)
            .connect_timeout(Duration::from_secs(10)).read_timeout(Duration::from_secs(60))
            .pool_idle_timeout(None).http2_keep_alive_interval(Duration::from_secs(30)).http2_keep_alive_while_idle(true)
            .build()?;
        let mut tools = if l.tools { crate::mcp::tools()["tools"].take() } else { json!([]) };
        if l.tools { tools.as_array_mut().unwrap().extend(l.more); }
        for t in tools.as_array_mut().into_iter().flatten() {
            t["input_schema"] = t["inputSchema"].take();
            t.as_object_mut().unwrap().remove("inputSchema");
            t["eager_input_streaming"] = true.into();
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let dead = Arc::new(AtomicBool::new(false));
        let mut chat = Chat { http, url: url.into(), model: l.model.into(), system: l.system, tools, messages: vec![], tool, on: Box::new(on), cost: 0.0, size: 0.0, rx, dead: dead.clone(), stop: Arc::default() };
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        std::thread::Builder::new().name("anthropic".into()).spawn(move || {
            rt.block_on(chat.run());
            chat.dead.store(true, SeqCst);
            // Or a request sent before `chat` is dropped would vanish without an error.
            chat.rx.close();
            // A tool may still be winding down; it holds its own dead permit.
            rt.shutdown_background();
            (chat.on)(Event::Exited(String::new()));
        })?;
        Ok(Arc::new(Self { tx, dead }))
    }
    fn tell(&self, c: Cmd) -> Result<()> { self.tx.send(c).map_err(|_| anyhow!("the connection was closed")) }
}

impl Agent for Session {
    fn send(&self, text: &str) -> Result<()> { self.tell(Cmd::Say(text.into())) }
    fn interrupt(&self) -> Result<()> { self.tell(Cmd::Stop) }
    fn usage(&self) -> Option<Usage> { None }
    fn alive(&self) -> bool { !self.dead.load(SeqCst) }
    fn kill(&self) { self.dead.store(true, SeqCst); let _ = self.tell(Cmd::Kill); }
}

struct Chat {
    http: Client,
    url: String,
    model: String,
    system: String,
    tools: Value,
    /// Only ever appended to within a turn: thinking is signed against everything before it, and the cache needs it too.
    messages: Vec<Value>,
    tool: Tool,
    on: On,
    cost: f64,
    /// Input tokens of the last step.
    size: f64,
    rx: mpsc::UnboundedReceiver<Cmd>,
    dead: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

/// How a reply, or the wait for it, ended early.
enum Cut {
    Stopped,
    Killed,
    /// Nothing was shown or run yet, so asking again is safe.
    Again(String, Duration),
    Failed(String),
    /// This conversation cannot go on; the next request starts a new one.
    Broken(String),
}

/// One streamed reply. Kept outside the reading future, so a stop loses nothing that already happened.
#[derive(Default)]
struct Reply { blocks: Vec<Value>, open: Option<(Value, String)>, runs: Vec<(String, JoinHandle<Result<Vec<Value>>>)>, usage: Value, reason: String, spoke: bool, ended: bool }

impl Chat {
    async fn run(&mut self) {
        // Opens the connection before the first request; costs nothing. A bad key is reported when it is used.
        tokio::spawn(self.http.get(format!("{}/v1/models/{}", self.url, self.model)).send());
        while let Some(c) = self.rx.recv().await {
            match c {
                Cmd::Say(t) => {
                    self.forget_shots();
                    self.stop = Arc::default();
                    let end = self.turn(t).await;
                    let over = matches!(end, Err(Cut::Broken(_))) || self.size > FULL;
                    // Before the turn is reported over, so the next one cannot pick this session.
                    if over { self.dead.store(true, SeqCst); }
                    let r = match end { Ok(()) => Ok(()), Err(Cut::Killed) => return, Err(Cut::Stopped) => Err("stopped".into()), Err(Cut::Again(m, _) | Cut::Failed(m) | Cut::Broken(m)) => Err(m) };
                    (self.on)(Event::TurnDone(r));
                    if over { return; }
                }
                Cmd::Stop => {}
                Cmd::Kill => return,
            }
        }
    }

    async fn turn(&mut self, text: String) -> Result<(), Cut> {
        self.say(vec![], text);
        let mut retried = false;
        loop {
            let mut more = vec![];
            let mut r = Reply::default();
            let mut body = json!({
                "model": self.model, "max_tokens": 16_000, "stream": true, "tools": self.tools, "messages": self.messages,
                "system": [{"type": "text", "text": self.system, "cache_control": {"type": "ephemeral"}}],
                "cache_control": {"type": "ephemeral"},
                // Within a long request the server leaves old results out. Not these: the runtime reports only changes to them.
                "context_management": {"edits": [{"type": "clear_tool_uses_20250919", "trigger": {"type": "input_tokens", "value": 50_000},
                    "keep": {"type": "tool_uses", "value": 3}, "clear_at_least": {"type": "input_tokens", "value": 10_000}, "exclude_tools": ["act", "wait", "screenshot", "camera"]}]},
            });
            if self.tools == json!([]) { body.as_object_mut().unwrap().remove("context_management"); }
            let req = self.http.post(format!("{}/v1/messages", self.url)).body(body.to_string());
            let mut end = {
                let read = read(req, &mut r, &self.on, &self.tool, &self.stop);
                tokio::pin!(read);
                loop {
                    tokio::select! {
                        biased;
                        c = self.rx.recv() => match c { Some(Cmd::Say(t)) => more.push(t), Some(Cmd::Stop) => break Err(Cut::Stopped), _ => break Err(Cut::Killed) },
                        e = &mut read => break e,
                    }
                }
            };
            if let Some(c) = cost(&self.model, &r.usage) { self.cost += c; (self.on)(Event::Cost(self.cost)); }
            if r.usage.is_object() { self.size = input(&r.usage).iter().sum(); }
            let mut results = vec![];
            for (id, run) in std::mem::take(&mut r.runs) {
                tokio::pin!(run);
                let out = loop {
                    if matches!(end, Err(Cut::Stopped | Cut::Killed)) {
                        // The runtime has already cut the action off; this only collects what it did.
                        self.stop.store(true, SeqCst);
                        break timeout(Duration::from_millis(1500), &mut run).await.unwrap_or_else(|_| Ok(Err(anyhow!("The user stopped this task."))));
                    }
                    tokio::select! {
                        biased;
                        c = self.rx.recv() => match c { Some(Cmd::Say(t)) => more.push(t), Some(Cmd::Stop) => end = Err(Cut::Stopped), _ => end = Err(Cut::Killed) },
                        out = &mut run => break out,
                    }
                };
                results.push(result(&id, out.unwrap_or_else(|_| Err(anyhow!("the tool failed inside Skyfall")))));
            }
            let ran = !results.is_empty();
            // Unfinished thinking, or thinking with nothing after it, is refused when sent back.
            if end.is_err() { while r.blocks.last().is_some_and(|b| matches!(b["type"].as_str(), Some("thinking" | "redacted_thinking"))) { r.blocks.pop(); } }
            // After `Again` the same request is sent once more, so nothing of the failed reply may stay.
            if !r.blocks.is_empty() { self.messages.push(json!({"role": "assistant", "content": r.blocks})); }
            if ran || !more.is_empty() { self.say(results, more.join("\n")); }
            match end {
                // Refused or out of room: this conversation would only fail again.
                Ok(()) if !matches!(r.reason.as_str(), "tool_use" | "end_turn" | "stop_sequence" | "max_tokens" | "pause_turn") => return Err(Cut::Broken(format!("the answer ended early ({})", r.reason))),
                Ok(()) if ran || !more.is_empty() => {}
                Ok(()) => match r.reason.as_str() {
                    "max_tokens" => return Err(Cut::Failed("the answer was too long and was cut off".into())),
                    _ => {
                        // The user may have added something in the last instant.
                        let mut late = vec![];
                        while let Ok(c) = self.rx.try_recv() { match c { Cmd::Say(t) => late.push(t), Cmd::Stop => return Err(Cut::Stopped), Cmd::Kill => return Err(Cut::Killed) } }
                        if late.is_empty() { return Ok(()); }
                        self.say(vec![], late.join("\n"));
                    }
                },
                // The steps already done are in the conversation, so it goes on from there and repeats none of them.
                Err(Cut::Failed(_)) if ran && !retried => retried = true,
                Err(Cut::Again(_, wait)) if !retried => {
                    retried = true;
                    tokio::select! {
                        () = sleep(wait) => {}
                        c = self.rx.recv() => match c { Some(Cmd::Say(t)) => self.say(vec![], t), Some(Cmd::Stop) => return Err(Cut::Stopped), _ => return Err(Cut::Killed) },
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn say(&mut self, mut content: Vec<Value>, text: String) {
        if !text.is_empty() { content.push(json!({"type": "text", "text": text})); }
        self.messages.push(json!({"role": "user", "content": content}));
    }

    /// shortcut: only between requests, because thinking must not change within one; a single request that takes
    /// some hundred screenshots would reach the API's 32 MB limit. Drop them mid-request if that ever happens.
    fn forget_shots(&mut self) {
        fn images(m: &mut [Value]) -> Vec<&mut Value> {
            m.iter_mut().filter_map(|m| m["content"].as_array_mut()).flatten().filter(|b| b["type"] == "tool_result").filter_map(|b| b["content"].as_array_mut()).flatten().filter(|c| c["type"] == "image").collect()
        }
        let mut shots = images(&mut self.messages);
        if shots.len() <= SHOTS { return; }
        shots.pop();
        for s in shots { *s = json!({"type": "text", "text": "(an old picture, removed)"}); }
        for m in &mut self.messages { if let Some(c) = m["content"].as_array_mut() { c.retain(|b| b["type"] != "thinking" && b["type"] != "redacted_thinking"); } }
        self.messages.retain(|m| m["content"].as_array().is_none_or(|c| !c.is_empty()));
    }
}

async fn read(req: RequestBuilder, r: &mut Reply, on: &On, tool: &Tool, stop: &Arc<AtomicBool>) -> Result<(), Cut> {
    let lost = |r: &Reply| {
        let m = "the connection to Anthropic was lost".to_owned();
        if r.spoke || !r.runs.is_empty() { Cut::Failed(m) } else { Cut::Again(m, Duration::from_millis(300)) }
    };
    let mut res = match req.send().await { Ok(x) => x, Err(_) => return Err(Cut::Again("Anthropic could not be reached. Check the internet connection".into(), Duration::from_millis(300))) };
    if !res.status().is_success() { return Err(refused(res).await); }
    // Reading may go on while others act, but an action waits for everything before it and holds up everything after it.
    let order = Arc::new(RwLock::new(()));
    let mut buf = vec![];
    while !r.ended {
        let Ok(Some(part)) = res.chunk().await else { return Err(lost(r)) };
        buf.extend_from_slice(&part);
        while let Some(n) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=n).collect();
            let Some(v) = line.strip_prefix(b"data:").and_then(|d| serde_json::from_slice::<Value>(d).ok()) else { continue };
            if v["type"] == "error" {
                let e = failure(v["error"]["type"].as_str().unwrap_or_default(), v["error"]["message"].as_str().unwrap_or_default(), None);
                return Err(match e { Cut::Again(m, _) if r.spoke || !r.runs.is_empty() => Cut::Failed(m), e => e });
            }
            event(&v, r, on, tool, stop, &order);
        }
    }
    Ok(())
}

fn event(v: &Value, r: &mut Reply, on: &On, tool: &Tool, stop: &Arc<AtomicBool>, order: &Arc<RwLock<()>>) {
    let mut count = |u: &Value| for (k, n) in u.as_object().into_iter().flatten() { if !n.is_null() { r.usage[k] = n.clone(); } };
    match v["type"].as_str().unwrap_or_default() {
        "message_start" => count(&v["message"]["usage"]),
        "message_delta" => { count(&v["usage"]); r.reason = v["delta"]["stop_reason"].as_str().unwrap_or_default().into(); }
        "message_stop" => r.ended = true,
        "content_block_start" => r.open = Some((v["content_block"].clone(), String::new())),
        "content_block_delta" => {
            let (Some((b, input)), d) = (&mut r.open, &v["delta"]) else { return };
            let (field, text) = match d["type"].as_str().unwrap_or_default() {
                "input_json_delta" => return input.push_str(d["partial_json"].as_str().unwrap_or_default()),
                "text_delta" => ("text", &d["text"]),
                "thinking_delta" => ("thinking", &d["thinking"]),
                "signature_delta" => ("signature", &d["signature"]),
                _ => return,
            };
            let text = text.as_str().unwrap_or_default();
            b[field] = (b[field].as_str().unwrap_or_default().to_owned() + text).into();
            if field == "text" { r.spoke = true; on(Event::TextDelta(text.into())); }
        }
        "content_block_stop" => {
            let Some((mut b, input)) = r.open.take() else { return };
            if b["type"] == "text" {
                let t = b["text"].as_str().unwrap_or_default();
                // The API does not take empty text back.
                if t.is_empty() { return; }
                on(Event::Text(t.into()));
            }
            if b["type"] == "tool_use" {
                let args = if input.is_empty() { Ok(json!({})) } else { serde_json::from_str::<Value>(&input) };
                let args = args.ok().filter(Value::is_object);
                b["input"] = args.clone().unwrap_or_else(|| json!({"INVALID_JSON": input}));
                let (name, tool, stop, order) = (b["name"].as_str().unwrap_or_default().to_owned(), tool.clone(), stop.clone(), order.clone());
                let run = tokio::spawn(async move {
                    let args = args.context("the input was not complete, valid JSON, so nothing was run")?;
                    let alone = matches!(name.as_str(), "act" | "highlight" | "wait" | "camera" | "mail_write" | "calendar_write" | "whatsapp_send");
                    // The lock is first come, first served, and tasks of one thread start in the order they were made.
                    let (_all, _one) = if alone { (Some(order.write().await), None) } else { (None, Some(order.read().await)) };
                    tokio::task::spawn_blocking(move || {
                        // A call that starts late must not land in the next task.
                        if stop.load(SeqCst) { Err(anyhow!("The user stopped this task.")) } else { tool(&name, args) }
                    }).await?
                });
                r.runs.push((b["id"].as_str().unwrap_or_default().into(), run));
            }
            r.blocks.push(b);
        }
        _ => {}
    }
}

fn result(id: &str, r: Result<Vec<Value>>) -> Value {
    let (content, failed) = match r {
        Ok(c) => (c.into_iter().map(|c| if c["type"] == "image" { json!({"type": "image", "source": {"type": "base64", "media_type": c["mimeType"], "data": c["data"]}}) } else { c }).collect(), false),
        Err(e) => (vec![json!({"type": "text", "text": format!("{e:#}")})], true),
    };
    json!({"type": "tool_result", "tool_use_id": id, "content": content, "is_error": failed})
}

async fn refused(res: Response) -> Cut {
    let (status, wait) = (res.status(), res.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse::<u64>().ok()));
    let v: Value = res.text().await.ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let kind = match status {
        StatusCode::UNAUTHORIZED => "authentication_error", StatusCode::FORBIDDEN => "permission_error", StatusCode::TOO_MANY_REQUESTS => "rate_limit_error",
        s if s.as_u16() == 529 => "overloaded_error", s if s.is_server_error() => "api_error", _ => "",
    };
    failure(kind, v["error"]["message"].as_str().unwrap_or(status.as_str()), wait)
}

fn failure(kind: &str, message: &str, wait: Option<u64>) -> Cut {
    match kind {
        "authentication_error" => Cut::Failed("the Anthropic key was not accepted. Check it in Settings, AI".into()),
        "permission_error" => Cut::Failed(format!("this Anthropic key may not do that. {message}")),
        // The runtime shows a long wait better than silence does.
        "rate_limit_error" => match wait {
            Some(s) if s > 5 => Cut::Failed(format!("the rate limit of this Anthropic key is reached. Try again in {s} seconds")),
            s => Cut::Again("the rate limit of this Anthropic key is reached. Try again in a minute".into(), Duration::from_secs(s.unwrap_or(2))),
        },
        "overloaded_error" => Cut::Again("Anthropic is overloaded at the moment. Try again shortly".into(), Duration::from_secs(1)),
        "api_error" | "timeout_error" => Cut::Again("Anthropic had an internal error. Try again shortly".into(), Duration::from_millis(500)),
        _ => Cut::Broken(message.into()),
    }
}

fn input(u: &Value) -> [f64; 3] { ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"].map(|k| u[k].as_f64().unwrap_or(0.0)) }

/// Dollars. Prices per million tokens as of December 2026: input, cache read, output; writing to the cache costs a quarter more than input.
fn cost(model: &str, u: &Value) -> Option<f64> {
    let [fresh, read, write] = input(u);
    let long = if fresh + read + write > 100_000.0 { 5.0 } else { 1.0 };
    let (i, c, o) = match model {
        m if m.starts_with("claude-haiku-5-5") => (0.1 * long, 0.01 * long, 0.5 * long),
        m if m.starts_with("claude-sonnet-5-6") => (2.0, 0.1, 10.0),
        m if m.starts_with("claude-opus-5-6") => (4.0, 0.2, 20.0),
        _ => return None,
    };
    u.is_object().then(|| (fresh * i + read * c + write * i * 1.25 + u["output_tokens"].as_f64().unwrap_or(0.0) * o) / 1e6)
}

#[cfg(test)]
#[path = "anthropic_tests.rs"]
mod tests;
