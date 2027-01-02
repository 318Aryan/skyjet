//! Commands the frontend may call. Only Skyjet's own bundled pages can reach these.
use skyfall_core::{VoiceEvent, lock};
use crate::{App, shell};
use serde_json::{Value, json};
use skyfall_core::ui::Settings;
#[cfg(windows)]
use std::process::Command;
use tauri::{AppHandle, Manager, State};

pub type R<T> = Result<T, String>;
pub fn e(x: impl std::fmt::Display) -> String { format!("{x:#}") }

#[tauri::command] pub fn snapshot(a: State<App>) -> Value { a.rt.snapshot() }
#[tauri::command(async)] pub fn submit(a: State<App>, text: String) { a.rt.submit(&text) }
/// Words as speech brings them, for bench/live, whose run.ps1 allows it.
#[tauri::command(async)]
pub fn hear(a: State<App>, utterance: u64, text: String, over: bool) -> R<()> {
    if std::env::var_os("SKYJET_EXAM").is_none() { return Err("only for the live exam".into()) }
    a.rt.on_voice(if text.is_empty() { VoiceEvent::SpeechStart { utterance } }
        else if over { VoiceEvent::Final { utterance, text, confidence: 0.95, alternatives: vec![], since_speech_end_ms: 250.0, secondary: false } }
        else { VoiceEvent::Partial { utterance, text, audio_lag_ms: 0.0, paused: false } });
    Ok(())
}
#[tauri::command(async)] pub fn set_listening(a: State<App>, on: bool) { a.rt.talk(on) }
#[tauri::command(async)]
pub fn control(a: State<App>, op: String) {
    match op.as_str() { "pause" => a.rt.pause(), "resume" => a.rt.resume(), _ => a.rt.stop() }
}
#[tauri::command(async)] pub fn new_conversation(a: State<App>) -> R<()> { a.rt.new_conversation().map_err(e) }
#[tauri::command] pub fn approve(a: State<App>, id: u64, allow: bool) { a.rt.answer(id, allow) }
#[tauri::command] pub fn set_bar_parts(app: AppHandle, width: u32, height: u32, parts: Vec<skyfall_core::Rect>) -> R<shell::Room> { shell::set_bar_parts(&app, width, height, parts).map_err(e) }
#[tauri::command(async)] pub fn drag_bar(app: AppHandle) { shell::drag_bar(&app) }
#[tauri::command] pub fn landed(app: AppHandle, trip: u64) { shell::landed(&app, trip) }
#[tauri::command] pub fn hide_bar(app: AppHandle) { shell::hide_bar(&app) }
/// The monitor below an overlay, for the moment its view moves in on a mark. Kept only in memory, and only by that page.
#[tauri::command(async)]
pub fn view(w: tauri::WebviewWindow, a: State<App>) -> R<tauri::ipc::Response> {
    let private = a.rt.may_look().filter(|_| w.label().starts_with("overlay-")).ok_or("no picture now")?;
    #[cfg(windows)]
    let area = { let (p, s) = (w.inner_position().map_err(e)?, w.inner_size().map_err(e)?); skyfall_core::Rect { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 } };
    #[cfg(target_os = "macos")]
    let area = shell::native::frame(&w).ok_or("no picture now")?;
    skyfall_win::view(area, private).map(tauri::ipc::Response::new).map_err(e)
}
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

#[tauri::command(async)]
pub fn memory_list(a: State<App>, kind: String) -> R<Vec<skyfall_brain::Item>> { a.rt.store.list(&kind).map_err(e) }
#[tauri::command(async)]
pub fn memory_put(a: State<App>, kind: String, key: String, value: String) -> R<i64> {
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
    if let Err(err) = std::fs::remove_file(a.data.join(crate::runtime::WRONG)) && err.kind() != std::io::ErrorKind::NotFound { return Err(err.to_string()); }
    // Losing the private and blocked app lists here would quietly weaken privacy.
    a.rt.store.save_settings(&settings).map_err(e)?;
    a.rt.refresh_brain();
    Ok(())
}
#[tauri::command(async)] pub fn run_workflow(a: State<App>, name: String) -> R<()> { a.rt.run_workflow(&name).map_err(e) }
#[tauri::command(async)] pub fn save_workflow(a: State<App>, name: String) -> R<()> { a.rt.save_workflow(&name).map_err(e) }
#[tauri::command(async)]
pub fn actions_log(a: State<App>, limit: u32) -> R<Vec<skyfall_brain::Entry>> { a.rt.store.actions(limit).map_err(e) }
#[tauri::command(async)] pub fn clear_log(a: State<App>) -> R<()> { a.rt.store.clear_actions().map_err(e) }

#[tauri::command(async)]
pub fn diagnostics(a: State<App>) -> Value {
    let (cpu, mem) = usage();
    let claude = crate::claude::cli_version();
    let codex = crate::codex::cli_version();
    json!({
        "metrics": a.rt.metrics.summary(), "cpu_percent": cpu, "memory_mb": mem,
        "voice": *lock(&a.voice_status),
        "claude": {"found": claude.is_ok(), "version": claude.as_ref().ok(), "error": claude.as_ref().err().map(e)},
        "codex": codex,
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
/// Listens to the lines of the voice training. Nothing that is said is acted on, as in a rehearsal.
#[tauri::command(async)]
pub fn train_voice(a: State<App>, on: bool) -> R<()> {
    let v = a.voice.get().ok_or("voice is not running")?;
    v.train(on);
    a.rt.rehearse(on);
    Ok(())
}
#[tauri::command(async)] pub fn keep_voice_line(a: State<App>) { if let Some(v) = a.voice.get() { v.keep_line() } }
#[tauri::command(async)] pub fn finish_voice(a: State<App>) -> R<()> { a.voice.get().ok_or("voice is not running")?.finish_training().map_err(e) }
#[tauri::command(async)] pub fn delete_voice(a: State<App>) -> R<()> { a.voice.get().ok_or("voice is not running")?.delete_speaker().map_err(e) }
#[tauri::command(async)] pub fn voice_enrolled(a: State<App>) -> bool { a.voice.get().is_some_and(|v| v.speaker_enrolled()) }

#[tauri::command(async)]
pub fn setup_status(a: State<App>) -> Value {
    let dir = crate::model_dir(&a.rt.settings().voice.model_dir, &a.data).unwrap_or_else(|| a.data.join("models"));
    let second = a.rt.settings().voice.second_files();
    let missing = crate::models::missing(&dir, second);
    let bytes = |optional: bool| missing.iter().filter(|p| p.optional == optional).map(|p| p.bytes).sum::<u64>();
    json!({"required_bytes": bytes(false), "optional_bytes": bytes(true), "second": second.is_some(), "download": crate::models::progress(),
           "voice": *lock(&a.voice_status)})
}
#[tauri::command(async)]
pub fn download_models(app: AppHandle, a: State<App>, optional: bool) {
    let dir = crate::model_dir(&a.rt.settings().voice.model_dir, &a.data).unwrap_or_else(|| a.data.join("models"));
    let second = a.rt.settings().voice.second_files().filter(|_| optional);
    std::thread::spawn(move || match crate::models::download(&dir, second) {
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
/// The extension that reads web pages at once.
#[tauri::command(async)]
pub fn browser_status(a: State<App>) -> Value {
    json!({"allowed": skyfall_win::web::allowed(&a.data), "connected": skyfall_win::web::web().browsers(), "folder": skyfall_win::web::folder(&a.data)})
}
/// Only ever after a click in Settings.
#[tauri::command(async)]
pub fn browser_allow(a: State<App>, on: bool) -> R<()> { if on { skyfall_win::web::allow(&a.data) } else { skyfall_win::web::forbid(&a.data) }.map_err(e) }
#[tauri::command(async)]
pub fn browser_show(browser: String) -> R<()> { skyfall_win::web::show(&browser).map_err(e) }
#[cfg(target_os = "macos")]
#[tauri::command(async)] pub fn permissions() -> skyfall_win::Permissions { skyfall_win::permissions() }
#[cfg(target_os = "macos")]
#[tauri::command(async)] pub fn ask_permission(which: String) -> R<()> { skyfall_win::ask_permission(&which).map_err(e) }
/// Only these pages: the interface never passes an address.
#[tauri::command(async)]
pub fn open_page(page: String) -> R<()> {
    let url = match page.as_str() {
        "claude_keys" => "https://platform.claude.com/settings/keys",
        "claude_install" => "https://code.claude.com/docs/en/setup",
        "claude_terms" => "https://code.claude.com/docs/en/legal-and-compliance",
        "gemini_keys" => "https://aistudio.google.com/apikey",
        "gemini_terms" => "https://ai.google.dev/gemini-api/terms",
        "grok_keys" => "https://console.x.ai",
        "grok_terms" => "https://x.ai/legal/terms-of-service-enterprise",
        "ollama" => if cfg!(windows) { "https://ollama.com/download/windows" } else { "https://ollama.com/download/mac" },
        "openai_keys" => "https://platform.openai.com/api-keys",
        "openai_install" => "https://learn.chatgpt.com/docs/codex/cli",
        "openai_terms" => "https://learn.chatgpt.com/docs/app-server",
        "google_client" => "https://console.cloud.google.com/auth/overview/personal",
        "google_apis" => "https://console.cloud.google.com/flows/enableapi?apiid=gmail.googleapis.com,calendar-json.googleapis.com",
        "whatsapp_setup" => "https://developers.facebook.com/documentation/business-messaging/whatsapp/get-started",
        _ => return Err("unknown page".into()),
    };
    #[cfg(windows)]
    return Command::new("explorer.exe").arg(url).spawn().map(|_| ()).map_err(e);
    #[cfg(target_os = "macos")]
    crate::providers::browse(url).map_err(e)
}
/// Lets the user try the microphone; nothing they say is acted on.
#[tauri::command(async)]
pub fn rehearse(a: State<App>, on: bool) { a.rt.rehearse(on) }
#[tauri::command(async)]
pub fn finish_setup(app: AppHandle, a: State<App>) -> R<()> {
    a.rt.save_settings(Settings { onboarded: true, ..a.rt.settings() }).map_err(e)?;
    shell::close_setup(&app);
    Ok(())
}
