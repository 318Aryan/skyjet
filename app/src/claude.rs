//! Drives the user's own, unmodified Claude Code CLI over its documented stream-json interface.
//! Skyjet never reads or stores Claude credentials; the CLI handles sign-in itself.
use skyfall_core::lock;
use crate::agent::{self, Agent, Event, Launch, Usage, Window};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::{Arc, Mutex, atomic::{AtomicU64, Ordering::Relaxed}};

pub struct Session {
    stdin: Mutex<ChildStdin>,
    child: Mutex<Child>,
    /// Of the last turn.
    effort: Mutex<&'static str>,
    size: Arc<AtomicU64>,
}

#[cfg(target_os = "macos")]
pub fn find_cli() -> Option<std::path::PathBuf> { crate::mac::program("claude") }
#[cfg(windows)]
pub fn find_cli() -> Option<std::path::PathBuf> {
    // Besides PATH, the places its installers use: a new install is not on this process's PATH yet.
    let known = [("USERPROFILE", ".local\\bin"), ("LOCALAPPDATA", "Microsoft\\WinGet\\Links"), ("APPDATA", "npm\\node_modules\\@anthropic-ai\\claude-code\\bin")];
    let known = known.into_iter().filter_map(|(v, d)| Some(std::path::PathBuf::from(std::env::var_os(v)?).join(d)));
    std::env::split_paths(&std::env::var_os("PATH")?).chain(known).map(|d| d.join("claude.exe")).find(|p| p.is_file())
}

pub fn cli_version() -> Result<String> {
    let exe = find_cli().context("Claude Code (claude.exe) was not found. Install it from https://claude.com/claude-code and sign in")?;
    let out = agent::quiet(&exe).arg("--version").output()?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Asks Claude Code who is signed in. Skyjet only shows this; it never sees the credentials.
pub fn sign_in() -> Value {
    let Some(exe) = find_cli() else { return Value::Null };
    let out = agent::quiet(&exe).args(["auth", "status"]).stdin(Stdio::null()).output();
    out.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default()
}
/// How much of the plan is used. Claude Code answers this itself, without a request to the model.
pub fn allowance() -> Option<Vec<Value>> {
    let out = agent::quiet(&find_cli()?).args(["-p", "/usage", "--model", "haiku", "--output-format", "json", "--no-session-persistence", "--setting-sources", "", "--strict-mcp-config", "--tools", ""])
        .current_dir(std::env::temp_dir()).stdin(Stdio::null()).output().ok()?;
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    Some(windows(v["result"].as_str()?)).filter(|w| !w.is_empty())
}
/// Reads lines such as "Current week (all models): 21% used · resets Jan 2, 2027, 2:30pm (Asia/Kolkata)".
fn windows(text: &str) -> Vec<Value> {
    text.lines().filter_map(|l| {
        let (what, rest) = l.trim().strip_prefix("Current ")?.split_once(": ")?;
        let used: f64 = rest.split_once("% used")?.0.trim().parse().ok()?;
        let resets = rest.split_once("resets ").map(|(_, r)| r.split(" (").next().unwrap_or(r).trim());
        let label = match what { "session" => "5 hours".into(), "week (all models)" => "Week".into(), w => w.replace("week (", "Week, ").replace(')', "") };
        Some(json!({"label": label, "used_percent": used, "resets_at": null, "resets": resets}))
    }).collect()
}
/// A Claude Code sign-in can also be a Console account, which is billed by use.
pub fn on_a_plan(v: &Value) -> bool { v["loggedIn"] == true && matches!(v["authMethod"].as_str(), Some("claude.ai" | "oauth_token")) }

impl Session {
    pub fn start(l: Launch, on: impl Fn(Event) + Send + 'static) -> Result<Arc<Self>> {
        let exe = find_cli().context("Claude Code (claude.exe) was not found. Install it and sign in, then try again")?;
        // An empty folder, so no project instructions are picked up.
        let cwd = std::env::temp_dir().join("skyfall-claude");
        std::fs::create_dir_all(&cwd)?;
        let mut cmd = agent::quiet(&exe);
        cmd.args(["-p", "--verbose", "--input-format", "stream-json", "--output-format", "stream-json", "--include-partial-messages"])
            // No built-in tools, no user connectors or hooks, nothing but Skyjet's own gated tools.
            .args(["--tools", "", "--strict-mcp-config", "--setting-sources", "", "--permission-prompts", "none"])
            // Screenshots pass through the session; do not leave them in transcripts on disk.
            .arg("--no-session-persistence")
            .args(["--model", l.model, "--system-prompt", &l.system])
            .current_dir(cwd)
            // A step may wait for the user's approval.
            .env("MCP_TOOL_TIMEOUT", "900000")
            .env("MAX_MCP_OUTPUT_TOKENS", "50000")
            // Gives up after about half a minute instead of several: nobody expects an old request to be carried out much later.
            .env("CLAUDE_CODE_MAX_RETRIES", "6")
            // An inherited level would beat this one and every later change.
            .args(["--effort", l.effort]).env_remove("CLAUDE_CODE_EFFORT_LEVEL")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if l.tools {
            let mcp = json!({"mcpServers": {"skyfall": {"type": "stdio", "command": agent::me()?, "args": ["--mcp"]}}});
            cmd.args(["--allowedTools", "mcp__skyfall", "--mcp-config", &mcp.to_string()]).env("SKYFALL_PIPE", l.pipe).env("SKYFALL_TOKEN", l.token);
        }
        if let Some(k) = l.api_key { cmd.arg("--bare").env("ANTHROPIC_API_KEY", k); }
        let mut child = cmd.spawn().context("could not start Claude Code")?;
        agent::leash(&mut child)?;
        let (stdin, stdout, stderr) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), child.stderr.take().unwrap());
        let errors = agent::first_errors(stderr);
        let size = Arc::new(AtomicU64::new(0));
        let seen = size.clone();
        std::thread::Builder::new().name("claude-out".into()).spawn(move || {
            let mut call = None;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                if v["type"] == "result" { let u = &v["usage"]; tracing::info!("claude turn: estimated ${} since it started; this turn: input {}, cache read {}, cache write {}, output {}", v["total_cost_usd"], u["input_tokens"], u["cache_read_input_tokens"], u["cache_creation_input_tokens"], u["output_tokens"]); if let Some(c) = v["total_cost_usd"].as_f64() { on(Event::Cost(c)); } }
                if let Some(n) = context_size(&v) { seen.store(n, Relaxed); }
                if let Some(a) = coming(&v, &mut call) { on(Event::Coming(a)); }
                if let Some(e) = parse(&v) { on(e); }
            }
            on(Event::Exited(errors.join().unwrap_or_default()));
        })?;
        Ok(Arc::new(Self { stdin: Mutex::new(stdin), child: Mutex::new(child), effort: Mutex::new(l.effort), size }))
    }

    fn write(&self, v: Value) -> Result<()> {
        let mut s = lock(&self.stdin);
        writeln!(s, "{v}")?;
        Ok(s.flush()?)
    }
}

impl Agent for Session {
    fn send(&self, text: &str) -> Result<()> {
        self.write(json!({"type": "user", "message": {"role": "user", "content": text}}))
    }
    fn think(&self, effort: &'static str) {
        let mut now = lock(&self.effort);
        if *now == effort { return; }
        tracing::info!("claude: effort {effort}");
        // A program that is gone fails at the request itself, where the user hears of it.
        let _ = self.write(json!({"type": "control_request", "request_id": "effort", "request": {"subtype": "apply_flag_settings", "settings": {"effortLevel": effort}}}));
        *now = effort;
    }
    fn size(&self) -> u64 { self.size.load(Relaxed) }
    fn interrupt(&self) -> Result<()> {
        self.write(json!({"type": "control_request", "request_id": "stop", "request": {"subtype": "interrupt"}}))
    }
    fn alive(&self) -> bool {
        matches!(lock(&self.child).try_wait(), Ok(None))
    }
    fn kill(&self) { let _ = lock(&self.child).kill(); }
}

/// What the model read for this one answer. The sums at the end of a turn count every step.
fn context_size(v: &Value) -> Option<u64> {
    let u = (v["type"] == "assistant").then(|| &v["message"]["usage"])?;
    Some(["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"].iter().filter_map(|k| u[k].as_u64()).sum()).filter(|n| *n > 0)
}

/// The first action of a call, once it is complete. `call` is what was written of the call so far, `None` when no more is needed.
fn coming(v: &Value, call: &mut Option<String>) -> Option<Value> {
    if v["event"]["type"] == "content_block_start" { *call = Some(String::new()); }
    let part = v["event"]["delta"]["partial_json"].as_str()?;
    let all = call.as_mut()?;
    all.push_str(part);
    if !part.contains('}') { return None; }
    let actions = all.split_once("\"actions\"")?.1.trim_start_matches(|c: char| c == ':' || c == '[' || c.is_whitespace());
    let first = serde_json::Deserializer::from_str(actions).into_iter().next()?.ok()?;
    *call = None;
    Some(first)
}

fn parse(v: &Value) -> Option<Event> {
    match v["type"].as_str()? {
        "stream_event" if v["event"]["delta"]["type"] == "text_delta" => Some(Event::TextDelta(v["event"]["delta"]["text"].as_str()?.into())),
        "assistant" => {
            let t: String = v["message"]["content"].as_array()?.iter().filter_map(|b| b["text"].as_str()).collect();
            (!t.is_empty()).then_some(Event::Text(t))
        }
        "result" => Some(Event::TurnDone(if v["is_error"] == true || v["subtype"] != "success" {
            Err(v["result"].as_str().or(v["errors"][0].as_str()).or(v["subtype"].as_str()).unwrap_or("unknown error").into())
        } else { Ok(()) })),
        // It tries again by itself, first after half a second and then ever more slowly. The third time it is no hiccup any more.
        "system" if v["subtype"] == "api_retry" && v["attempt"] == 3 => Some(Event::Waiting(match v["error_status"].as_i64() {
            Some(n) => format!("Claude is not answering (error {n}). Trying again…"),
            None => "Claude cannot be reached. Check the internet connection. Trying again…".into(),
        })),
        "rate_limit_event" => Some(Event::Usage(usage(&v["rate_limit_info"]))),
        _ => None,
    }
}

fn usage(i: &Value) -> Usage {
    let label = |k: &str| match k { "five_hour" => "5 hours".into(), "seven_day" => "Week".into(), "overage" => "Paid credits".into(), k => k.replace("seven_day_", "Week, ").replace('_', " ") };
    let window = |k: &str, w: &Value| Window { label: label(k), used_percent: w["utilization"].as_f64().map(|u| u * 100.0), resets_at: w["resetsAt"].as_i64() };
    let windows = match i["unifiedWindows"].as_object() {
        Some(m) => m.iter().map(|(k, w)| window(k, w)).collect(),
        None => i["rateLimitType"].as_str().map(|k| window(k, i)).into_iter().collect(),
    };
    let paid = i["isUsingOverage"] == true;
    Usage { windows, exhausted: paid || i["status"] == "rejected", paid }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_the_stream_lines_we_rely_on() {
        let p = |s: &str| parse(&serde_json::from_str(s).unwrap());
        assert!(matches!(p(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hi"}}}"#), Some(Event::TextDelta(t)) if t == "Hi"));
        assert!(matches!(p(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Done."}]}}"#), Some(Event::Text(t)) if t == "Done."));
        let retry = |n| p(&format!(r#"{{"type":"system","subtype":"api_retry","attempt":{n},"max_retries":6,"retry_delay_ms":2231,"error_status":null,"error":"unknown"}}"#));
        assert!(retry(1).is_none() && retry(4).is_none(), "said once, and not for a hiccup");
        assert!(matches!(retry(3), Some(Event::Waiting(t)) if t.contains("internet connection")));
        assert!(p(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"x","input":{}}]}}"#).is_none());
        assert!(matches!(p(r#"{"type":"result","subtype":"success","is_error":false,"result":"ok"}"#), Some(Event::TurnDone(Ok(())))));
        assert!(matches!(p(r#"{"type":"result","subtype":"error_during_execution"}"#), Some(Event::TurnDone(Err(_)))));
        assert!(matches!(p(r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in"}"#), Some(Event::TurnDone(Err(m))) if m == "Not logged in"));
    }

    #[test]
    fn the_first_action_is_known_before_the_call_is_complete() {
        let mut call = None;
        let mut line = |event: Value| coming(&json!({"type": "stream_event", "event": event}), &mut call);
        let part = |s: &str| json!({"type": "content_block_delta", "delta": {"type": "input_json_delta", "partial_json": s}});
        assert!(line(part("}")).is_none(), "no call has begun");
        assert!(line(json!({"type": "content_block_start"})).is_none());
        for p in ["{\"goal\": \"a {b}\", \"act", "ions\": [{\"kind\":\"open_url\",", "\"url\":\"https://a.example/{x}"] { assert!(line(part(p)).is_none()); }
        assert_eq!(line(part("y\"}, {\"kind\":")), Some(json!({"kind": "open_url", "url": "https://a.example/{x}y"})));
        assert!(line(part("\"scroll\"}]}")).is_none(), "told once");
    }

    #[test]
    fn knows_how_much_is_read_again() {
        let s = |s: &str| context_size(&serde_json::from_str(s).unwrap());
        assert_eq!(s(r#"{"type":"assistant","message":{"content":[],"usage":{"input_tokens":2,"cache_read_input_tokens":7000,"cache_creation_input_tokens":500}}}"#), Some(7502));
        assert_eq!(s(r#"{"type":"assistant","message":{"content":[]}}"#), None);
        assert_eq!(s(r#"{"type":"result","usage":{"cache_read_input_tokens":900000}}"#), None, "that is the sum of all steps");
    }

    #[test]
    fn reads_the_plan_allowance() {
        let w = windows("You are using your subscription\n\nCurrent session: 4% used · resets 3:45pm (Asia/Kolkata)\nCurrent week (all models): 21% used · day 6 of 7 · resets Jan 2, 2027, 2:30pm (Asia/Kolkata)\nCurrent week (Fable): 0% used\nLast 24h · 845 requests");
        assert_eq!(json!(w), json!([{"label": "5 hours", "used_percent": 4.0, "resets_at": null, "resets": "3:45pm"}, {"label": "Week", "used_percent": 21.0, "resets_at": null, "resets": "Jan 2, 2027, 2:30pm"}, {"label": "Week, Fable", "used_percent": 0.0, "resets_at": null, "resets": null}]));
        let u = |s: &str| match parse(&json!({"type": "rate_limit_event", "rate_limit_info": serde_json::from_str::<Value>(s).unwrap()})) { Some(Event::Usage(u)) => u, _ => panic!() };
        let ok = u(r#"{"status":"allowed","resetsAt":9,"rateLimitType":"seven_day","isUsingOverage":false,"unifiedWindows":{"seven_day":{"utilization":0.02,"resetsAt":9,"status":"allowed"}}}"#);
        assert_eq!(ok, Usage { windows: vec![Window { label: "Week".into(), used_percent: Some(2.0), resets_at: Some(9) }], exhausted: false, paid: false });
        assert!(u(r#"{"status":"rejected","resetsAt":9,"rateLimitType":"five_hour"}"#).exhausted);
        let over = u(r#"{"status":"allowed","isUsingOverage":true}"#);
        assert!(over.exhausted && over.paid);
    }
    #[test]
    fn a_console_sign_in_is_not_a_plan() {
        assert!(on_a_plan(&json!({"loggedIn": true, "authMethod": "claude.ai"})));
        for v in [json!({"loggedIn": true, "authMethod": "api_key"}), json!({"loggedIn": false, "authMethod": "claude.ai"}), Value::Null] { assert!(!on_a_plan(&v)); }
    }
}
