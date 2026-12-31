//! Drives OpenAI's own, unmodified Codex CLI through `codex app-server`, its documented interface for other programs.
//! Codex does the ChatGPT sign-in and keeps the credentials; Skyjet only gives it a private folder, so the user's own
//! Codex settings, tools and sign-in are neither used nor changed.
use skyjet_core::lock;
use crate::agent::{self, Agent, Event, Launch, Usage, Window};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering::SeqCst}, mpsc};
use std::time::{Duration, Instant};

const REPLY: Duration = Duration::from_secs(20);
/// Codex comes with a shell, a browser, helpers and more. Skyjet's gate must be the only way to act, so all of it is off.
/// `environments: []` in `thread/start` removes file access as well. Checked against 0.154 and 0.180.
const OFF: &[&str] = &["shell_tool", "unified_exec", "apps", "plugins", "remote_plugin", "hooks", "browser_use", "browser_use_external", "in_app_browser",
    "computer_use", "image_generation", "multi_agent", "multi_agent_v2", "goals", "tool_suggest", "skill_search", "sleep_tool", "view_image", "memories",
    "shell_snapshot", "workspace_dependencies"];
const CONFIG: &[&str] = &["agents.enabled=false", "web_search=\"disabled\"", "sandbox_mode=\"read-only\"", "approval_policy=\"never\"", "project_doc_max_bytes=0",
    "include_environment_context=false", "include_permissions_instructions=false", "include_apps_instructions=false", "skills.include_instructions=false",
    "history.persistence=\"none\"", "analytics.enabled=false", "check_for_update_on_startup=false", "model_reasoning_effort=\"low\""];

/// The real program: npm's `codex` is only a script around it.
pub fn find_cli() -> Option<PathBuf> {
    const NPM: &str = "node_modules\\@openai\\codex\\node_modules\\@openai\\codex-win32-x64\\vendor\\x86_64-pc-windows-msvc\\bin\\codex.exe";
    let var = |v: &str, d: &str| std::env::var_os(v).map(|p| PathBuf::from(p).join(d));
    let packages = var("LOCALAPPDATA", "Microsoft\\WinGet\\Packages").and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("OpenAI.Codex_")).map(|e| e.path().join("codex-x86_64-pc-windows-msvc.exe"));
    let path = std::env::var_os("PATH")?;
    let dirs = std::env::split_paths(&path).chain(var("APPDATA", "npm")).chain(var("LOCALAPPDATA", "Microsoft\\WinGet\\Links"));
    let found = dirs.flat_map(|d| [d.join("codex.exe"), d.join(NPM)]).chain(packages).find(|p| p.is_file())?;
    // WinGet's entry is a link, and Codex looks for its helper programs beside itself.
    let real = std::fs::canonicalize(&found).unwrap_or(found);
    Some(real.to_str().and_then(|p| p.strip_prefix(r"\\?\")).map(PathBuf::from).unwrap_or(real))
}
pub fn cli_version() -> Option<String> {
    let out = agent::quiet(&find_cli()?).arg("--version").output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().trim_start_matches("codex-cli ").to_owned()).filter(|v| !v.is_empty())
}

struct Rpc { stdin: Mutex<ChildStdin>, child: Mutex<Child>, waiting: Mutex<HashMap<u64, mpsc::Sender<Result<Value>>>>, next: AtomicU64 }

impl Rpc {
    /// `plan` decides the only kind of sign-in Codex may use, so a plan can never fall back to a key or the other way round.
    fn open(data: &Path, plan: bool, mcp: Option<&Launch>, on: impl Fn(&str, &Value) + Send + 'static) -> Result<Arc<Self>> {
        let exe = find_cli().context("Codex is not installed. Open Settings, AI")?;
        let mut home = data.join(if plan { "codex" } else { "codex-api" });
        // Codex ties its sign-in to this folder, so one from before the new name stays in use where it is.
        if plan && !home.exists() && let Some(old) = skyjet_core::old_data(data).map(|o| o.join("codex")).filter(|o| o.exists()) { home = old; }
        let cwd = home.join("empty");
        std::fs::create_dir_all(&cwd)?;
        let mut cmd = agent::quiet(&exe);
        cmd.arg("app-server");
        let mut set = |c: &str| { cmd.arg("-c").arg(c); };
        for c in CONFIG { set(c); }
        for f in OFF { set(&format!("features.{f}=false")); }
        // The key itself is kept by Skyjet in Windows Credential Manager, so Codex holds it in memory only.
        set(if plan { "forced_login_method=\"chatgpt\"" } else { "forced_login_method=\"api\"" });
        set(if plan { "cli_auth_credentials_store=\"auto\"" } else { "cli_auth_credentials_store=\"ephemeral\"" });
        if let Some(l) = mcp {
            // Skyjet's own gate asks for approval, and a step may wait for the user.
            let me = json!(agent::me()?);
            set(&format!("mcp_servers.skyjet={{command={me},args=[\"--mcp\"],env_vars=[\"SKYJET_PIPE\",\"SKYJET_TOKEN\"],default_tools_approval_mode=\"approve\",tool_timeout_sec=900,required=true}}"));
            cmd.env("SKYJET_PIPE", l.pipe).env("SKYJET_TOKEN", l.token);
        }
        let mut child = cmd.current_dir(cwd).env("CODEX_HOME", home).env("RUST_LOG", "error")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().context("could not start Codex")?;
        agent::leash(&mut child)?;
        let (stdin, stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let errors = agent::first_errors(child.stderr.take().unwrap());
        let rpc = Arc::new(Self { stdin: Mutex::new(stdin), child: Mutex::new(child), waiting: Mutex::default(), next: AtomicU64::new(1) });
        let r = rpc.clone();
        std::thread::Builder::new().name("codex-out".into()).spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                match (v["method"].as_str(), v["id"].as_u64()) {
                    // Codex asks for permission to do something itself. It never gets it.
                    (Some(m), _) if v.get("id").is_some() => { tracing::warn!("codex: refused {m}"); let _ = r.write(json!({"id": v["id"], "error": {"code": -32601, "message": "Not allowed in Skyjet"}})); }
                    (Some(m), _) => on(m, &v["params"]),
                    (None, Some(id)) => {
                        // Before the caller wakes up, so that a stop right after the start finds the turn.
                        if v["result"]["turn"]["id"].is_string() { on("turn/started", &v["result"]); }
                        if let Some(tx) = lock(&r.waiting).remove(&id) {
                            let _ = tx.send(if v["error"].is_null() { Ok(v["result"].clone()) } else { Err(anyhow!("{}", v["error"]["message"].as_str().unwrap_or("Codex refused the request"))) });
                        }
                    }
                    _ => {}
                }
            }
            lock(&r.waiting).clear();
            on("exited", &json!(errors.join().unwrap_or_default()));
        })?;
        let hello = json!({"clientInfo": {"name": "skyjet", "title": "Skyjet", "version": env!("CARGO_PKG_VERSION")}, "capabilities": {"experimentalApi": true}});
        if let Err(e) = rpc.ask("initialize", hello).and_then(|_| rpc.write(json!({"method": "initialized"}))) { rpc.kill(); return Err(e); }
        Ok(rpc)
    }
    fn write(&self, v: Value) -> Result<()> {
        let mut s = lock(&self.stdin);
        writeln!(s, "{v}")?;
        Ok(s.flush()?)
    }
    /// Sends without waiting; the answer arrives on the channel.
    fn post(&self, method: &str, params: Value) -> Result<mpsc::Receiver<Result<Value>>> {
        let (id, (tx, rx)) = (self.next.fetch_add(1, SeqCst), mpsc::channel());
        lock(&self.waiting).insert(id, tx);
        self.write(json!({"id": id, "method": method, "params": params}))?;
        Ok(rx)
    }
    fn ask(&self, method: &str, params: Value) -> Result<Value> {
        self.post(method, params)?.recv_timeout(REPLY).map_err(|_| anyhow!("Codex did not answer ({method})"))?
    }
    fn usage(&self) -> Option<Usage> { self.ask("account/rateLimits/read", Value::Null).ok().map(|v| usage(&v)) }
    fn alive(&self) -> bool { matches!(lock(&self.child).try_wait(), Ok(None)) }
    fn kill(&self) { let _ = lock(&self.child).kill(); }
}

fn usage(v: &Value) -> Usage {
    let r = &v["rateLimits"];
    let windows: Vec<Window> = ["primary", "secondary"].iter().map(|k| &r[k]).filter(|w| !w["usedPercent"].is_null()).map(|w| Window {
        label: match w["windowDurationMins"].as_i64() { Some(10080) => "Week".into(), Some(m) if m >= 1440 => format!("{} days", m / 1440), Some(m) if m >= 60 => format!("{} hours", m / 60), _ => "Allowance".into() },
        used_percent: w["usedPercent"].as_f64(), resets_at: w["resetsAt"].as_i64(),
    }).collect();
    // OpenAI's own verdict comes first; percentages are only a fallback when it is missing.
    let exhausted = v["ordinaryUsageAllowed"].as_bool().map_or_else(
        || r["rateLimitReachedType"].is_string() || windows.iter().any(|w| w.used_percent.is_some_and(|u| u >= 100.0)), |ok| !ok);
    let credits = r["credits"]["hasCredits"] == true || r["credits"]["unlimited"] == true;
    Usage { paid: exhausted && credits, exhausted, windows }
}

pub struct Session { rpc: Arc<Rpc>, thread: String, turn: Arc<Mutex<Option<String>>>, plan: bool }

impl Session {
    pub fn start(l: Launch, plan: bool, on: impl Fn(Event) + Send + 'static) -> Result<Arc<Self>> {
        let turn = Arc::new(Mutex::new(None));
        let t = turn.clone();
        let rpc = Rpc::open(l.data, plan, l.tools.then_some(&l), move |method, p| {
            match method { "turn/started" => *lock(&t) = p["turn"]["id"].as_str().map(str::to_owned), "turn/completed" => *lock(&t) = None, _ => {} }
            if method == "thread/tokenUsage/updated" { let u = &p["tokenUsage"]["last"]; tracing::info!("codex step: input {}, cached {}, output {}", u["inputTokens"], u["cachedInputTokens"], u["outputTokens"]); }
            if let Some(e) = event(method, p) { on(e); }
        })?;
        let ready = (|| {
            if let Some(k) = &l.api_key { rpc.ask("account/login/start", json!({"type": "apiKey", "apiKey": k}))?; }
            else if rpc.ask("account/read", json!({}))?["account"].is_null() { bail!("ChatGPT is not connected. Open Settings, AI"); }
            let mut p = json!({"baseInstructions": l.system, "ephemeral": true, "environments": [], "sandbox": "read-only", "approvalPolicy": "never"});
            if !l.model.is_empty() { p["model"] = json!(l.model); }
            rpc.ask("thread/start", p)?["thread"]["id"].as_str().map(str::to_owned).context("Codex did not start a conversation")
        })();
        match ready { Ok(thread) => Ok(Arc::new(Self { rpc, thread, turn, plan })), Err(e) => { rpc.kill(); Err(e) } }
    }
}

impl Agent for Session {
    fn send(&self, text: &str) -> Result<()> {
        let input = json!([{"type": "text", "text": text}]);
        let running = lock(&self.turn).clone();
        match running {
            Some(id) => self.rpc.ask("turn/steer", json!({"threadId": self.thread, "expectedTurnId": id, "input": input})),
            None => self.rpc.ask("turn/start", json!({"threadId": self.thread, "input": input})),
        }.map(|_| ())
    }
    fn interrupt(&self) -> Result<()> {
        let id = lock(&self.turn).clone().context("no turn is running")?;
        self.rpc.post("turn/interrupt", json!({"threadId": self.thread, "turnId": id})).map(|_| ())
    }
    fn usage(&self) -> Option<Usage> { self.plan.then(|| self.rpc.usage()).flatten() }
    fn alive(&self) -> bool { self.rpc.alive() }
    fn kill(&self) { self.rpc.kill() }
}

fn event(method: &str, p: &Value) -> Option<Event> {
    Some(match method {
        "item/agentMessage/delta" => Event::TextDelta(p["delta"].as_str()?.into()),
        "item/completed" if p["item"]["type"] == "agentMessage" => Event::Text(p["item"]["text"].as_str().filter(|t| !t.is_empty())?.into()),
        "turn/completed" if p["turn"]["status"] == "failed" => Event::TurnDone(Err(p["turn"]["error"]["message"].as_str().unwrap_or("the request failed").into())),
        "turn/completed" => Event::TurnDone(Ok(())),
        // Only the plan's main allowance; other models may have their own. An update can be partial, so one without numbers is skipped.
        "account/rateLimits/updated" if matches!(p["rateLimits"]["limitId"].as_str(), None | Some("codex")) && !p["rateLimits"]["primary"].is_null() => Event::Usage(usage(p)),
        "exited" => Event::Exited(p.as_str().unwrap_or_default().into()),
        _ => return None,
    })
}

/// What Codex knows about the ChatGPT sign-in: `{account, usage}`.
pub fn status(data: &Path) -> Result<(Value, Option<Usage>)> {
    let rpc = Rpc::open(data, true, None, |_, _| {})?;
    let r = rpc.ask("account/read", json!({})).map(|v| v["account"].clone());
    let usage = r.as_ref().ok().filter(|a| !a.is_null()).and_then(|_| rpc.usage());
    remember_models(&rpc);
    rpc.kill();
    Ok((r?, usage))
}
pub fn logout(data: &Path) -> Result<()> {
    let rpc = Rpc::open(data, true, None, |_, _| {})?;
    let r = rpc.ask("account/logout", Value::Null);
    rpc.kill();
    r.map(|_| ())
}

static MODELS: Mutex<Vec<[String; 2]>> = Mutex::new(Vec::new());
fn remember_models(rpc: &Rpc) {
    let Ok(v) = rpc.ask("model/list", json!({})) else { return };
    let list = v["data"].as_array().into_iter().flatten().filter_map(|m| Some([m["model"].as_str()?.to_owned(), m["displayName"].as_str()?.to_owned()])).collect();
    *lock(&MODELS) = list;
}
/// Id and name of the models Codex offers.
pub fn models(data: &Path) -> Vec<[String; 2]> {
    let known = lock(&MODELS).clone();
    if !known.is_empty() { return known; }
    if let Ok(rpc) = Rpc::open(data, true, None, |_, _| {}) { remember_models(&rpc); rpc.kill(); }
    lock(&MODELS).clone()
}

/// Codex's own browser sign-in. `open` shows OpenAI's page; Codex receives the answer, not Skyjet.
pub fn login(data: &Path, cancel: &AtomicBool, open: impl FnOnce(&str) -> Result<()>) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let rpc = Rpc::open(data, true, None, move |m, p| if matches!(m, "account/login/completed" | "exited") { let _ = tx.send(p.clone()); })?;
    let r = (|| {
        let l = rpc.ask("account/login/start", json!({"type": "chatgpt"}))?;
        let url = l["authUrl"].as_str().filter(|u| u.starts_with("https://auth.openai.com/")).context("Codex gave an unexpected sign-in address")?;
        open(url)?;
        let until = Instant::now() + Duration::from_secs(600);
        loop {
            if cancel.load(SeqCst) || Instant::now() > until {
                let _ = rpc.ask("account/login/cancel", json!({"loginId": l["loginId"]}));
                bail!(if cancel.load(SeqCst) { "Cancelled" } else { "The sign-in took too long. Try again" });
            }
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(p) if p["success"] == true => return Ok(()),
                Ok(p) => bail!("{}", p["error"].as_str().unwrap_or("The sign-in did not finish")),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => bail!("Codex closed during the sign-in"),
            }
        }
    })();
    rpc.kill();
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_messages_we_rely_on() {
        assert!(matches!(event("item/agentMessage/delta", &json!({"delta": "Hi"})), Some(Event::TextDelta(t)) if t == "Hi"));
        assert!(matches!(event("item/completed", &json!({"item": {"type": "agentMessage", "text": "Done."}})), Some(Event::Text(t)) if t == "Done."));
        assert!(event("item/completed", &json!({"item": {"type": "mcpToolCall"}})).is_none());
        assert!(matches!(event("turn/completed", &json!({"turn": {"status": "completed"}})), Some(Event::TurnDone(Ok(())))));
        assert!(matches!(event("turn/completed", &json!({"turn": {"status": "failed", "error": {"message": "limit"}}})), Some(Event::TurnDone(Err(m))) if m == "limit"));
        assert!(event("account/rateLimits/updated", &json!({"rateLimits": {"limitId": "other", "primary": {"usedPercent": 100}}})).is_none());
    }
    #[test]
    fn bought_credits_count_as_paid_only_once_the_allowance_is_gone() {
        let v = |used: i32, allowed: Value, credits: bool| usage(&json!({"ordinaryUsageAllowed": allowed, "rateLimits": {"primary": {"usedPercent": used, "windowDurationMins": 300, "resetsAt": 5}, "credits": {"hasCredits": credits, "unlimited": false}}}));
        let u = v(40, Value::Null, true);
        assert!(!u.exhausted && !u.paid);
        assert_eq!(u.windows, [Window { label: "5 hours".into(), used_percent: Some(40.0), resets_at: Some(5) }]);
        assert!(v(100, Value::Null, true).paid);
        assert!(v(100, Value::Null, false).exhausted && !v(100, Value::Null, false).paid);
        // OpenAI's verdict beats the percentage, both ways.
        assert!(v(40, json!(false), true).paid);
        assert!(!v(100, json!(true), true).exhausted);
    }
}
