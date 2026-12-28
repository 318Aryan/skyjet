//! Commands the frontend may call. Only Skyfall's own bundled pages can reach these.
use crate::{App, shell};
use serde_json::{Value, json};
use skyfall_core::ui::Settings;
use std::process::Command;
use tauri::{AppHandle, Manager, State};

type R<T> = Result<T, String>;
fn e(x: impl std::fmt::Display) -> String { format!("{x:#}") }

#[tauri::command] pub fn snapshot(a: State<App>) -> Value { a.rt.snapshot() }
#[tauri::command(async)] pub fn submit(a: State<App>, text: String) { a.rt.submit(&text) }
#[tauri::command(async)] pub fn set_listening(a: State<App>, on: bool) { a.rt.set_listening(on) }
#[tauri::command(async)]
pub fn control(a: State<App>, op: String) {
    match op.as_str() { "pause" => a.rt.pause(), "resume" => a.rt.resume(), _ => a.rt.stop() }
}
#[tauri::command(async)] pub fn new_conversation(a: State<App>) -> R<()> { a.rt.new_conversation().map_err(e) }
#[tauri::command] pub fn approve(a: State<App>, id: u64, allow: bool) { a.rt.answer(id, allow) }
#[tauri::command] pub fn set_bar_size(app: AppHandle, width: u32, height: u32) -> R<()> { shell::set_bar_size(&app, width, height).map_err(e) }
#[tauri::command] pub fn hide_bar(app: AppHandle) { shell::hide_bar(&app) }
#[tauri::command] pub fn quit(app: AppHandle) { shell::quit(&app) }
#[tauri::command(async)] pub fn open_settings(app: AppHandle) -> R<()> { shell::open_settings(&app).map_err(e) }

#[tauri::command(async)]
pub fn save_settings(app: AppHandle, a: State<App>, settings: Settings) -> R<()> {
    let old = a.rt.settings();
    // Register new shortcuts first: a shortcut that cannot be claimed must not be saved.
    shell::apply_shortcuts(&app, &old, &settings).map_err(e)?;
    a.rt.save_settings(settings.clone()).map_err(e)?;
    if old.theme != settings.theme { shell::set_theme(&app, &settings.theme); }
    if old.voice != settings.voice && let (Some(v), Some(cfg)) = (a.voice.get(), crate::voice_config(&a)) { v.configure(cfg); }
    Ok(())
}

/// Says why a shortcut cannot be used, before anything is changed.
#[tauri::command(async)]
pub fn check_shortcut(app: AppHandle, a: State<App>, which: String, keys: String) -> R<()> { shell::check_shortcut(&app, &a.rt.settings(), &which, &keys).map_err(e) }
#[tauri::command(async)] pub fn shortcut_status(app: AppHandle) -> Value { shell::shortcut_status(&app) }
/// The latest different requests, newest first.
#[tauri::command(async)]
pub fn recent_tasks(a: State<App>) -> R<Vec<String>> {
    let mut seen: Vec<String> = vec![];
    for t in a.rt.store.tasks(40).map_err(e)? { if seen.len() < 4 && t.text.chars().count() <= 80 && !seen.contains(&t.text) { seen.push(t.text); } }
    Ok(seen)
}

const KINDS: [&str; 6] = ["alias", "website", "vocabulary", "preference", "correction", "workflow"];
fn kind(k: &str) -> R<()> { if KINDS.contains(&k) { Ok(()) } else { Err(format!("unknown memory kind {k}")) } }

#[tauri::command(async)]
pub fn memory_list(a: State<App>, kind: String) -> R<Value> {
    self::kind(&kind)?;
    serde_json::to_value(a.rt.store.list(&kind).map_err(e)?).map_err(e)
}
#[tauri::command(async)]
pub fn memory_put(a: State<App>, kind: String, key: String, value: String) -> R<i64> {
    self::kind(&kind)?;
    let id = a.rt.store.put(&kind, &key, &value).map_err(e)?;
    a.rt.refresh_brain();
    Ok(id)
}
#[tauri::command(async)]
pub fn memory_delete(a: State<App>, id: i64) -> R<()> { a.rt.store.delete(id).map_err(e)?; a.rt.refresh_brain(); Ok(()) }
#[tauri::command(async)]
pub fn memory_wipe(a: State<App>) -> R<()> {
    let settings = a.rt.settings();
    a.rt.store.wipe_all().map_err(e)?;
    // Losing the private and blocked app lists here would quietly weaken privacy.
    a.rt.store.save_settings(&settings).map_err(e)?;
    a.rt.refresh_brain();
    Ok(())
}
#[tauri::command(async)] pub fn run_workflow(a: State<App>, name: String) -> R<()> { a.rt.run_workflow(&name).map_err(e) }
#[tauri::command(async)] pub fn save_workflow(a: State<App>, name: String) -> R<()> { a.rt.save_workflow(&name).map_err(e) }
#[tauri::command(async)]
pub fn actions_log(a: State<App>, limit: u32) -> R<Value> { serde_json::to_value(a.rt.store.actions(limit).map_err(e)?).map_err(e) }
#[tauri::command(async)] pub fn clear_log(a: State<App>) -> R<()> { a.rt.store.clear_actions().map_err(e) }

#[tauri::command(async)]
pub fn diagnostics(a: State<App>) -> Value {
    let (cpu, mem) = usage();
    let claude = crate::claude::cli_version();
    json!({
        "metrics": a.rt.metrics.summary(), "cpu_percent": cpu, "memory_mb": mem,
        "voice": *a.voice_status.lock().unwrap_or_else(|p| p.into_inner()),
        "claude": {"found": claude.is_ok(), "version": claude.as_ref().ok(), "error": claude.as_ref().err().map(e)},
        "monitors": a.rt.desktop.monitors(),
    })
}

/// This process and everything it started (WebView2, Claude Code).
fn usage() -> (f32, f64) {
    use sysinfo::{MINIMUM_CPU_UPDATE_INTERVAL, Pid, ProcessesToUpdate, System};
    let mut s = System::new();
    s.refresh_processes(ProcessesToUpdate::All, true);
    std::thread::sleep(MINIMUM_CPU_UPDATE_INTERVAL);
    s.refresh_processes(ProcessesToUpdate::All, true);
    let mut ours = vec![Pid::from_u32(std::process::id())];
    let mut n = 0;
    while n < ours.len() {
        let parent = ours[n];
        ours.extend(s.processes().iter().filter(|(p, x)| x.parent() == Some(parent) && !ours.contains(p)).map(|(p, _)| *p).collect::<Vec<_>>());
        n += 1;
    }
    let procs: Vec<_> = ours.iter().filter_map(|p| s.process(*p)).collect();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
    (procs.iter().map(|p| p.cpu_usage()).sum::<f32>() / cores, procs.iter().map(|p| p.memory()).sum::<u64>() as f64 / 1_048_576.0)
}

#[tauri::command(async)]
pub fn input_devices() -> R<Value> {
    serde_json::to_value(skyfall_voice::input_devices().map_err(e)?).map_err(e)
}
#[tauri::command(async)] pub fn enroll_voice(a: State<App>) -> R<()> { a.voice.get().ok_or("voice is not running")?.enroll_speaker(12.0).map_err(e) }
#[tauri::command(async)] pub fn delete_voice(a: State<App>) -> R<()> { a.voice.get().ok_or("voice is not running")?.delete_speaker().map_err(e) }
#[tauri::command(async)] pub fn voice_enrolled(a: State<App>) -> bool { a.voice.get().is_some_and(|v| v.speaker_enrolled()) }

fn key() -> R<keyring::Entry> { keyring::Entry::new("Skyfall", "anthropic-api-key").map_err(e) }
pub fn read_key() -> Option<String> { key().ok()?.get_password().ok() }
#[tauri::command(async)]
pub fn set_api_key(key: String) -> R<()> {
    let k = key.trim();
    if k.is_empty() || k.chars().any(|c| c.is_whitespace() || c.is_control()) { return Err("that does not look like an API key".into()); }
    if accepted(k) == Some(false) { return Err("Anthropic did not accept this key. Copy it again from the Console.".into()); }
    self::key()?.set_password(k).map_err(e)
}
/// Lists models, which is free. `None` when Anthropic could not be reached. The key goes through stdin, never the command line.
fn accepted(key: &str) -> Option<bool> {
    use std::{io::Write, os::windows::process::CommandExt, process::Stdio};
    if key.contains(['"', '\\']) { return Some(false); }
    let curl = std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("System32\\curl.exe");
    let mut c = Command::new(curl).args(["-s", "-m", "10", "-o", "NUL", "-w", "%{http_code}", "-K", "-", "https://api.anthropic.com/v1/models"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn().ok()?;
    write!(c.stdin.take()?, "header = \"x-api-key: {key}\"\nheader = \"anthropic-version: 2023-06-01\"\n").ok()?;
    match String::from_utf8_lossy(&c.wait_with_output().ok()?.stdout).trim() { "200" => Some(true), "401" | "403" => Some(false), _ => None }
}

#[tauri::command(async)]
pub fn setup_status(a: State<App>) -> Value {
    let dir = crate::model_dir(&a.rt.settings().voice.model_dir, &a.data).unwrap_or_else(|| a.data.join("models"));
    let parts = crate::models::parts();
    let bytes = |optional: bool| parts.iter().filter(|p| p.optional == optional && !dir.join(&p.to).exists()).map(|p| p.bytes).sum::<u64>();
    json!({"required_bytes": bytes(false), "optional_bytes": bytes(true), "download": crate::models::progress(),
           "voice": *a.voice_status.lock().unwrap_or_else(|p| p.into_inner())})
}
#[tauri::command(async)]
pub fn download_models(app: AppHandle, a: State<App>, optional: bool) {
    let dir = crate::model_dir(&a.rt.settings().voice.model_dir, &a.data).unwrap_or_else(|| a.data.join("models"));
    std::thread::spawn(move || match crate::models::download(&dir, optional) {
        Ok(()) => {
            let st = app.state::<App>();
            if optional {
                let mut s = st.rt.settings();
                s.voice.secondary_enabled = true;
                let _ = st.rt.save_settings(s);
                if let (Some(v), Some(cfg)) = (st.voice.get(), crate::voice_config(&st)) { v.configure(cfg); }
            }
            crate::start_voice(app.clone());
        }
        Err(e) => tracing::warn!("models: {e:#}"),
    });
}
#[tauri::command(async)] pub fn cancel_download() { crate::models::cancel() }
#[tauri::command(async)]
pub fn claude_status() -> Value {
    let v = crate::claude::cli_version();
    json!({"version": v.ok(), "sign_in": crate::claude::sign_in()})
}
/// Installs Claude Code from Anthropic's WinGet package, in a window the user can read and close.
#[tauri::command(async)]
pub fn install_claude() -> R<()> {
    use std::os::windows::process::CommandExt;
    let winget = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Microsoft\\WindowsApps\\winget.exe");
    Command::new(winget).args(["install", "--id", "Anthropic.ClaudeCode", "--exact", "--source", "winget"]).creation_flags(0x10).spawn().map(|_| ())
        .map_err(|_| "Windows Package Manager was not found. Use the instructions link instead.".into())
}
/// Only these pages: the interface never passes an address.
#[tauri::command(async)]
pub fn open_page(page: String) -> R<()> {
    let url = match page.as_str() {
        "keys" => "https://platform.claude.com/settings/keys",
        "install" => "https://code.claude.com/docs/en/setup",
        "terms" => "https://code.claude.com/docs/en/legal-and-compliance",
        _ => return Err("unknown page".into()),
    };
    Command::new("explorer.exe").arg(url).spawn().map(|_| ()).map_err(e)
}
/// Lets the user try the microphone; nothing they say is acted on.
#[tauri::command(async)]
pub fn rehearse(a: State<App>, on: bool) { a.rt.rehearse(on) }
#[tauri::command] pub fn open_setup(app: AppHandle) -> R<()> { shell::open_setup(&app).map_err(e) }
#[tauri::command(async)]
pub fn finish_setup(app: AppHandle, a: State<App>) -> R<()> {
    a.rt.save_settings(Settings { onboarded: true, ..a.rt.settings() }).map_err(e)?;
    shell::close_setup(&app);
    Ok(())
}
#[tauri::command(async)] pub fn has_api_key() -> bool { read_key().is_some() }
#[tauri::command(async)]
pub fn clear_api_key() -> R<()> { match key()?.delete_credential() { Ok(()) | Err(keyring::Error::NoEntry) => Ok(()), Err(x) => Err(e(x)) } }

/// Lets the user finish Claude Code's own sign-in in a terminal; Skyfall never sees the credentials.
#[tauri::command(async)]
pub fn claude_sign_in() -> R<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x10;
    let exe = crate::claude::find_cli().ok_or("Claude Code is not installed")?;
    Command::new(exe).creation_flags(CREATE_NEW_CONSOLE).spawn().map(|_| ()).map_err(e)
}
