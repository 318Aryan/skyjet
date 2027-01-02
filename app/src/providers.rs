//! Connecting, switching and disconnecting AI providers. Sign-in always happens in the provider's own program.
use skyfall_core::lock;
use crate::{App, agent, claude, codex, commands::{R, e}, runtime::Runtime};
use anyhow::Context;
use serde_json::{Value, json};
#[cfg(windows)]
use std::path::PathBuf;
use std::{io::Write, process::{Command, Stdio}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::SeqCst}}, time::Duration};
use tauri::{AppHandle, Manager, State};

/// The one sign-in that can be under way.
static NOW: Mutex<Option<Connecting>> = Mutex::new(None);
static CANCEL: AtomicBool = AtomicBool::new(false);
#[derive(Clone, serde::Serialize)]
pub struct Connecting { provider: String, /** `install`, `sign_in`, `done` or `failed`. */ stage: &'static str, error: Option<String> }

fn now() -> std::sync::MutexGuard<'static, Option<Connecting>> { lock(&NOW) }
fn stage(provider: &str, stage: &'static str, error: Option<String>) { *now() = Some(Connecting { provider: provider.into(), stage, error }); }

/// The key that only writes speech down. Kept apart from the key for tasks, so that saving it never starts paying for those.
pub const LISTENING: &str = "listening";

fn entry(provider: &str) -> R<keyring::Entry> {
    let name = match provider { "api" => "anthropic-api-key", "openai_api" => "openai-api-key", "gemini" => "gemini-api-key", "grok" => "grok-api-key", LISTENING => "gemini-listening-key", _ => return Err("this provider has no key".into()) };
    keyring::Entry::new("Skyfall", name).map_err(e)
}
pub fn read_key(provider: &str) -> Option<String> { entry(provider).ok()?.get_password().ok() }

#[tauri::command(async)]
pub fn provider_status(a: State<App>, provider: String) -> R<Value> {
    let mut v = json!({"installed": true, "connected": false, "account": null, "plan": null, "problem": null});
    match provider.as_str() {
        "api" | "openai_api" => {
            v["connected"] = read_key(&provider).is_some().into();
            v["installed"] = (if provider == "api" { claude::find_cli() } else { codex::find_cli() }).is_some().into();
        }
        "gemini" | "grok" => v["connected"] = read_key(&provider).is_some().into(),
        "local" => {
            v["installed"] = crate::chat::local_runs().into();
            v["connected"] = (!crate::chat::models("local", None).is_empty()).into();
        }
        "claude_code" => {
            v["installed"] = claude::find_cli().is_some().into();
            let s = claude::sign_in();
            v["connected"] = claude::on_a_plan(&s).into();
            if claude::on_a_plan(&s) { v["account"] = s["email"].clone(); v["plan"] = s["subscriptionType"].clone(); }
            else if s["loggedIn"] == true { v["problem"] = "Claude Code is signed in to an account that is billed by use, not to a Claude plan. Connect to choose your plan.".into(); }
        }
        "chatgpt" => {
            v["installed"] = codex::find_cli().is_some().into();
            if v["installed"] == true {
                match codex::status(&a.data) {
                    Ok((acc, usage)) if !acc.is_null() => {
                        v["connected"] = true.into(); v["account"] = acc["email"].clone(); v["plan"] = acc["planType"].clone();
                        if let Some(u) = usage { a.rt.note_usage("chatgpt", u); }
                    }
                    Ok(_) => {}
                    Err(x) => v["problem"] = e(x).into(),
                }
            }
        }
        _ => return Err("unknown provider".into()),
    }
    let spent = a.rt.spending(&provider);
    for k in ["usage", "cost", "last_limit"] { v[k] = spent[k].clone(); }
    Ok(v)
}
/// Takes a few seconds, so only the page that shows it asks.
#[tauri::command(async)] pub fn claude_allowance() -> Option<Vec<Value>> { claude::allowance() }
#[tauri::command] pub fn connecting() -> Option<Connecting> { now().clone() }
#[tauri::command] pub fn cancel_connect() { CANCEL.store(true, SeqCst) }

/// Installs the provider's program if it is missing, then starts its own sign-in, and uses that provider once it worked.
#[tauri::command(async)]
pub fn connect(app: AppHandle, provider: String) -> R<()> {
    if !agent::is_plan(&provider) { return Err("unknown provider".into()); }
    {
        let mut n = now();
        if n.as_ref().is_some_and(|n| matches!(n.stage, "install" | "sign_in")) { return Err("Another sign-in is still open. Finish or cancel it first.".into()); }
        *n = Some(Connecting { provider: provider.clone(), stage: "sign_in", error: None });
    }
    CANCEL.store(false, SeqCst);
    std::thread::spawn(move || {
        let st = app.state::<App>();
        let r = install(&provider).and_then(|()| {
            stage(&provider, "sign_in", None);
            sign_in(&provider, &st.data)
        });
        match r {
            Ok(()) => {
                st.rt.forget_usage(&provider);
                let _ = select(&st.rt, &provider);
                stage(&provider, "done", None);
            }
            Err(_) if CANCEL.load(SeqCst) => *now() = None,
            Err(x) => stage(&provider, "failed", Some(x)),
        }
    });
    Ok(())
}
fn select(rt: &Arc<Runtime>, provider: &str) -> R<()> {
    let mut s = rt.settings();
    s.provider = provider.into();
    rt.save_settings(s).map_err(e)?;
    // The account may have changed even if the provider did not.
    rt.drop_session();
    Ok(())
}

/// Runs in a window the user can read, answer and close.
#[cfg(windows)]
fn in_window(mut c: Command, cancelled: &str) -> R<()> {
    use std::os::windows::process::CommandExt;
    let mut p = c.creation_flags(0x10).spawn().map_err(e)?;
    loop {
        match p.try_wait().map_err(e)? { Some(s) if s.success() => return Ok(()), Some(_) => return Err(cancelled.into()), None => {} }
        if CANCEL.load(SeqCst) { let _ = p.kill(); return Err("Cancelled".into()); }
        std::thread::sleep(Duration::from_millis(200));
    }
}
#[cfg(target_os = "macos")]
fn install(provider: &str) -> R<()> {
    let (found, name) = if agent::is_openai(provider) { (codex::find_cli().is_some(), "Codex") } else { (claude::find_cli().is_some(), "Claude Code") };
    if found { Ok(()) } else { Err(format!("Skyjet cannot install {name} on a Mac yet. Use the link below to install it yourself, then connect again.")) }
}
#[cfg(windows)]
fn install(provider: &str) -> R<()> {
    let here = || if agent::is_openai(provider) { codex::find_cli().is_some() } else { claude::find_cli().is_some() };
    if here() { return Ok(()); }
    stage(provider, "install", None);
    let (id, name) = if agent::is_openai(provider) { ("OpenAI.Codex", "Codex") } else { ("Anthropic.ClaudeCode", "Claude Code") };
    let winget = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Microsoft\\WindowsApps\\winget.exe");
    if std::fs::symlink_metadata(&winget).is_err() { return Err(format!("Windows Package Manager was not found. Use the link below to install {name} yourself.")); }
    let mut c = Command::new(winget);
    c.args(["install", "--id", id, "--exact", "--source", "winget"]);
    let r = in_window(c, &format!("{name} was not installed. Try again, or use the link below."));
    if here() { Ok(()) } else { r.and(Err(format!("{name} was installed but cannot be found yet. Restart Skyjet."))) }
}
pub fn browse(url: &str) -> anyhow::Result<()> {
    #[cfg(windows)]
    let mut c = Command::new("rundll32.exe");
    #[cfg(windows)]
    c.arg("url.dll,FileProtocolHandler");
    #[cfg(target_os = "macos")]
    let mut c = Command::new("/usr/bin/open");
    c.arg(url).spawn().context("Your browser could not be opened")?;
    Ok(())
}
fn sign_in(provider: &str, data: &std::path::Path) -> R<()> {
    if agent::is_openai(provider) {
        return codex::login(data, &CANCEL, browse).map_err(e);
    }
    // Claude Code needs its window: some browsers show a code to paste there.
    #[cfg(windows)]
    {
        let mut c = agent::quiet(&claude::find_cli().ok_or("Claude Code is not installed")?);
        c.args(["auth", "login"]);
        in_window(c, "The sign-in window was closed before it finished.")?;
    }
    #[cfg(target_os = "macos")]
    if claude::sign_in()["loggedIn"] != true { return Err("Skyjet cannot open this sign-in on a Mac yet. Open Terminal, run: claude auth login, then connect again here.".into()); }
    if claude::on_a_plan(&claude::sign_in()) { Ok(()) } else { Err("Claude Code is not signed in to a Claude plan. The free plan does not include Claude Code.".into()) }
}

/// Signs out in the provider's own program, or deletes the saved key.
#[tauri::command(async)]
pub fn disconnect(a: State<App>, provider: String) -> R<()> {
    match provider.as_str() {
        "claude_code" => {
            let out = agent::quiet(&claude::find_cli().ok_or("Claude Code is not installed")?).args(["auth", "logout"]).stdin(Stdio::null()).output().map_err(e)?;
            if claude::sign_in()["loggedIn"] == true { return Err(format!("Claude Code could not sign out. {}", String::from_utf8_lossy(&out.stderr).trim())); }
        }
        "chatgpt" => codex::logout(&a.data).map_err(e)?,
        p => match entry(p)?.delete_credential() { Ok(()) | Err(keyring::Error::NoEntry) => {} Err(x) => return Err(e(x)) },
    }
    if provider == LISTENING { a.rt.apply_listening(); return Ok(()); }
    a.rt.forget_usage(&provider);
    if a.rt.settings().provider == provider { a.rt.drop_session(); }
    Ok(())
}

#[tauri::command(async)] pub fn listening_status(a: State<App>) -> Value { a.rt.listening_status() }

/// Checks the key, saves it, and uses it: saving a key is choosing to pay by use.
#[tauri::command(async)]
pub fn set_api_key(a: State<App>, provider: String, key: String) -> R<()> {
    let k = key.trim();
    if k.is_empty() || k.chars().any(|c| c.is_whitespace() || c.is_control()) { return Err("That does not look like an API key.".into()); }
    let slot = entry(&provider)?;
    if accepted(&provider, k) == Some(false) { return Err(format!("{} did not accept this key. Copy it again.", if provider == LISTENING { "Google" } else { agent::maker(&provider) })); }
    slot.set_password(k).map_err(e)?;
    if provider == LISTENING { a.rt.apply_listening(); return Ok(()); }
    a.rt.forget_usage(&provider);
    select(&a.rt, &provider)
}
/// Lists models, which is free. `None` when the service could not be reached. The key goes through stdin, never the command line.
fn accepted(provider: &str, key: &str) -> Option<bool> {
    if key.contains(['"', '\\']) { return Some(false); }
    let (url, header) = if matches!(provider, LISTENING | "gemini") { ("https://generativelanguage.googleapis.com/v1beta/models?pageSize=1", format!("header = \"x-goog-api-key: {key}\"\n")) }
        else if provider != "api" { (if provider == "grok" { "https://api.x.ai/v1/models" } else { "https://api.openai.com/v1/models" }, format!("header = \"authorization: Bearer {key}\"\n")) }
        else { ("https://api.anthropic.com/v1/models", format!("header = \"x-api-key: {key}\"\nheader = \"anthropic-version: 2023-06-01\"\n")) };
    let mut c = agent::quiet(&crate::models::system("curl.exe")).args(["-s", "-m", "10", "-w", "\n%{http_code}", "-K", "-", url])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    c.stdin.take()?.write_all(header.as_bytes()).ok()?;
    // 403 can mean a key that may use models but not list them.
    let out = String::from_utf8_lossy(&c.wait_with_output().ok()?.stdout).into_owned();
    // Google and xAI answer 400 to a key that does not exist.
    match out.lines().last()? { "200" => Some(true), "401" => Some(false), "400" if out.contains("API_KEY_INVALID") || out.contains("Incorrect API key") => Some(false), _ => None }
}

/// The models Codex offers; empty when it is not installed.
#[tauri::command(async)] pub fn openai_models(a: State<App>) -> Vec<[String; 2]> { codex::models(&a.data) }
/// The models of Gemini, Grok or this PC; empty when it cannot be reached.
#[tauri::command(async)] pub fn other_models(provider: String) -> Vec<[String; 2]> { crate::chat::models(&provider, read_key(&provider)) }
