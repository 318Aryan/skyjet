#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// The MCP tool schema is one large json! literal.
#![recursion_limit = "256"]
mod agent;
mod chat;
mod claude;
mod codex;
mod commands;
mod connect;
mod ear;
mod mcp;
mod models;
mod circles;
mod page;
mod providers;
mod routes;
mod runtime;
mod shell;
#[cfg(target_os = "macos")]
mod mac;

/// The Mac crate has the same surface, under the same name.
#[cfg(target_os = "macos")]
extern crate skyfall_mac as skyfall_win;

use runtime::{Hooks, Runtime, Voice};
use skyfall_core::{Desktop, VoiceEvent, lock};
use skyfall_voice::VoiceEngine;
use skyfall_win::{WinDesktop, hotkeys::StopThread};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}, mpsc};
use tauri::{Emitter, Manager};

pub struct App {
    pub rt: Arc<Runtime>,
    pub data: PathBuf,
    pub voice: OnceLock<Arc<VoiceEngine>>,
    pub voice_status: Mutex<serde_json::Value>,
    pub stop: Mutex<Option<StopThread>>,
    pub voice_started: AtomicBool,
    /// Stands for Skyjet in the taskbar while none of its pages is open. A Mac has the Dock for that.
    #[cfg(windows)]
    pub taskbar: OnceLock<skyfall_win::taskbar::Button>,
    /// The drawn parts of the bar's window, relative to it.
    pub hits: Mutex<Vec<skyfall_core::Rect>>,
    /// The bar has been given its first position; after that the user's own placement is kept.
    pub placed: AtomicBool,
    /// The listening shortcut brought the bar up, so it goes away again by itself.
    pub summoned: AtomicBool,
    pub shown: AtomicBool,
    /// The tray icon is showing that the microphone is on.
    pub lit: AtomicBool,
    /// Counts state changes, so the bar only hides after a quiet moment.
    pub changes: AtomicU64,
    /// Counts what the AI's pointer sets off for, and says whether it is out of the orb.
    pub trip: AtomicU64,
    pub out: AtomicBool,
    /// When a step last needed a spot under the bar.
    pub aside: Mutex<Option<std::time::Instant>>,
}

impl Voice for VoiceEngine {
    fn set_listening(&self, on: bool) { self.set_listening(on); if on { ear::wake(self); } }
    fn set_busy(&self, on: bool) { self.set_busy(on) }
    fn set_vocabulary(&self, words: Vec<String>) { self.set_vocabulary(words) }
    fn set_endpoint_hint(&self, complete: bool) { self.set_endpoint_hint(complete) }
    fn end_utterance(&self) { self.end_utterance() }
    fn verifies_speaker(&self) -> bool { self.verifies_speaker() }
    fn set_cloud(&self, key: Option<String>, language: &str) { self.set_cloud(key, language) }
    fn set_ear(&self, on: bool) { ear::choose(self, on) }
    fn allow_cloud(&self, allowed: bool) { self.allow_cloud(allowed) }
    fn cloud_use(&self) -> (f64, Option<String>) { let s = self.cloud_status(); (s.dollars, s.problem) }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        if let Err(e) = mcp::bridge() { eprintln!("{e:#}"); std::process::exit(1); }
        return;
    }
    if skyfall_win::web::is_host() {
        if let Err(e) = skyfall_win::web::host() { eprintln!("{e:#}"); std::process::exit(1); }
        return;
    }
    skyfall_win::set_dpi_aware();
    // Windows starts it again after a crash, if it ran for a minute before. It never begins to listen by itself.
    #[cfg(windows)]
    {
        use windows::{Win32::System::Recovery::*, core::PCWSTR};
        if let Err(e) = unsafe { RegisterApplicationRestart(PCWSTR::null(), RESTART_NO_HANG | RESTART_NO_PATCH | RESTART_NO_REBOOT) } { eprintln!("no restart after a crash: {e}"); }
    }
    let r = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| shell::show_bar(app)))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| Ok(setup(app.handle())?))
        .invoke_handler(tauri::generate_handler![
            ear::ear_page, commands::snapshot, commands::submit, commands::hear, commands::set_listening, commands::control, commands::approve, commands::set_bar_parts, commands::drag_bar, commands::landed, commands::hide_bar, commands::view, commands::open_settings, commands::setup_status, commands::download_models, commands::cancel_download, providers::provider_status, providers::connect, providers::connecting, providers::claude_allowance, providers::cancel_connect, providers::disconnect, providers::set_api_key, providers::listening_status, providers::openai_models, providers::other_models,
            #[cfg(target_os = "macos")] commands::permissions, #[cfg(target_os = "macos")] commands::ask_permission,
            commands::open_page, commands::rehearse, commands::finish_setup, commands::save_settings, commands::memory_list, commands::memory_put, commands::memory_delete, commands::memory_wipe,
            commands::run_workflow, commands::save_workflow, commands::actions_log, commands::clear_log, commands::diagnostics, commands::input_devices,
            commands::train_voice, commands::keep_voice_line, commands::finish_voice, commands::delete_voice, commands::voice_enrolled,
            commands::check_shortcut, commands::shortcut_status, commands::new_conversation, commands::browser_status, commands::browser_allow, commands::browser_show,
            connect::connections, connect::connect_google, connect::cancel_connection, connect::connect_whatsapp, connect::disconnect_service,
        ])
        .on_window_event(|w, e| {
            // Closing the bar hides it; the tray keeps Skyjet running.
            if w.label() == "setup" && matches!(e, tauri::WindowEvent::Destroyed) { shell::setup_closed(w.app_handle()); }
            if w.label() == "settings" && matches!(e, tauri::WindowEvent::Destroyed) { shell::settings_closed(w.app_handle()); }
            if w.label() != "bar" { return; }
            match e {
                tauri::WindowEvent::CloseRequested { api, .. } => { api.prevent_close(); shell::hide_bar(w.app_handle()); }
                tauri::WindowEvent::Focused(true) => w.state::<App>().summoned.store(false, Relaxed),
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .map(|app| app.run(|_app, e| match e {
            tauri::RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
            // A click on Skyjet in the Dock.
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => if let Err(e) = shell::open_settings(_app) { tracing::error!("settings: {e:#}") },
            _ => {}
        }));
    if let Err(e) = r { tracing::error!("fatal: {e}"); std::process::exit(1); }
}

use skyfall_win::watch::Touch;

/// The folder Windows gives the copy from the Microsoft Store, and nothing for the normal one.
/// Anywhere else under AppData, new files of a Store app are hidden from curl, Codex and the browser.
#[cfg(windows)]
fn store_data() -> Option<PathBuf> {
    let folder = windows::Storage::ApplicationData::Current().and_then(|a| a.LocalFolder()?.Path()).ok()?;
    Some(PathBuf::from(folder.to_os_string()))
}

fn setup(app: &tauri::AppHandle) -> anyhow::Result<()> {
    // The override keeps a test or portable copy away from the installed one.
    #[cfg(target_os = "macos")]
    let store_data = || None;
    let data = match std::env::var_os("SKYFALL_DATA_DIR") { Some(d) => d.into(), None => store_data().map_or_else(|| app.path().app_local_data_dir(), Ok)? };
    std::fs::create_dir_all(&data)?;
    // After a crash it is started again at once, and the log says what went before.
    let _ = std::fs::rename(data.join("skyfall.log"), data.join("skyfall.old.log"));
    let log = std::fs::File::create(data.join("skyfall.log"))?;
    tracing_subscriber::fmt().with_ansi(false).with_writer(Mutex::new(log))
        // The websocket library would write the Gemini key into a detailed log.
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("SKYFALL_LOG").unwrap_or_else(|_| "info".into()).add_directive("tungstenite=info".parse()?)).init();
    // Only the place: the message may hold the user's words. A crash inside Windows itself is in its own event log.
    std::panic::set_hook(Box::new(|p| tracing::error!("panic at {}", p.location().map_or_else(|| "an unknown place".into(), ToString::to_string))));

    let store = Arc::new(skyfall_brain::Store::open(data.join("skyfall.db"))?);
    skyfall_win::web::refresh(&data);
    let desktop = WinDesktop::new()?;
    let (h1, h2, h3, d1, d2) = (app.clone(), app.clone(), app.clone(), desktop.clone(), desktop.clone());
    let own = |d: &WinDesktop, s: &skyfall_core::ui::Settings| d.set_own_shortcuts(&[&s.shortcut, &s.listen_shortcut, &s.stop_shortcut]);
    let hooks = Hooks {
        emit: Box::new(move |e| { if let skyfall_core::ui::UiEvent::Settings { settings } = &e { own(&d1, settings); } shell::on_event(&h1, &e); let _ = h1.emit("skyfall", e); }),
        own_rects: Box::new(move || shell::own_rects(&h2)),
        own_focused: Box::new(move || shell::own_focused(&h3)),
        since_user_input: Box::new(move || d2.since_user_input()),
        api_key: Box::new(providers::read_key),
        data: data.clone(),
    };
    let endpoint = Arc::new(mcp::Endpoint::random()?);
    let rt = Runtime::new(desktop.clone() as Arc<dyn Desktop>, store, endpoint.clone(), hooks)?;

    own(&desktop, &rt.settings());
    let r1 = rt.clone();
    let esc = Mutex::new(None::<std::time::Instant>);
    desktop.on_user_input(move |t| match t {
        Touch::Tab { quiet } => { if !r1.approve_by_tab(quiet) { r1.hands(); } }
        Touch::Esc => {
            // Twice within a second stops everything, whichever app has the keyboard.
            let twice = lock(&esc).replace(std::time::Instant::now()).is_some_and(|t| t.elapsed().as_secs_f32() < 1.0);
            if twice { let rt = r1.clone(); std::thread::spawn(move || rt.stop_if_busy()); } else { r1.hands(); }
        }
        _ => r1.hands(),
    });

    let serve = rt.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = mcp::serve(endpoint, serve.clone()).await { serve.say("notice", &format!("The AI tools are unavailable: {e:#}")); }
    });
    // App discovery finishes in the background.
    let r2 = rt.clone();
    desktop.on_apps_changed(move || r2.refresh_brain());

    let state = App { rt: rt.clone(), data, voice: Default::default(), voice_status: Mutex::new(serde_json::json!({"ready": false, "model": null, "error": null})), stop: Mutex::new(None), voice_started: Default::default(), #[cfg(windows)] taskbar: Default::default(), hits: Default::default(), placed: Default::default(), summoned: Default::default(), shown: Default::default(), lit: Default::default(), changes: Default::default(), trip: Default::default(), out: Default::default(), aside: Default::default() };
    app.manage(state);
    if let Some(n) = rt.store.notice() { rt.say("notice", n); }
    shell::build(app)?;
    let app = app.clone();
    std::thread::spawn(move || start_voice(app));
    Ok(())
}

pub fn model_dir(configured: &str, data: &std::path::Path) -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("models")));
    [(!configured.is_empty()).then(|| configured.into()), Some(data.join("models")), beside, option_env!("SKYFALL_DEV_MODELS").map(Into::into)]
        .into_iter().flatten().find(|p: &PathBuf| models::complete(p))
}

/// The voice settings with the folder the models are really in. `None` until they are downloaded.
pub fn voice_config(st: &App) -> Option<skyfall_core::VoiceConfig> {
    let mut cfg = st.rt.settings().voice;
    let dir = model_dir(&cfg.model_dir, &st.data)?;
    cfg.secondary_enabled &= dir.join("hinglish").is_dir();
    cfg.model_dir = dir.to_string_lossy().into_owned();
    Some(cfg)
}

/// Loads the models and then stays, passing on what the voice engine hears. Does nothing when it is already running.
fn start_voice(app: tauri::AppHandle) {
    let st = app.state::<App>();
    let rt = st.rt.clone();
    let set = |v| *lock(&st.voice_status) = v;
    let Some(cfg) = voice_config(&st) else {
        set(serde_json::json!({"ready": false, "model": null, "error": "The voice models are not downloaded yet."}));
        if rt.settings().onboarded { rt.say("notice", "Voice is off because its models are not downloaded. Open Settings, Voice to get them. Typing works."); }
        return;
    };
    if st.voice_started.swap(true, Relaxed) { return; }
    // Otherwise unclear speech would wait for a second model that is not there.
    let mut s = rt.settings();
    if s.voice.secondary_enabled != cfg.secondary_enabled { s.voice.secondary_enabled = cfg.secondary_enabled; let _ = rt.save_settings(s); }
    let (tx, rx) = mpsc::channel::<VoiceEvent>();
    match VoiceEngine::start(cfg, move |e| { let _ = tx.send(e); }) {
        Ok(v) => {
            let v = Arc::new(v);
            let _ = st.voice.set(v.clone());
            ear::start(app.clone(), Arc::downgrade(&v));
            let _ = rt.voice.set(v);
            rt.apply_listening();
            rt.refresh_brain();
            let mut ready = false;
            for e in rx {
                match &e {
                    VoiceEvent::Ready => { ready = true; set(serde_json::json!({"ready": true, "model": skyfall_voice::MODEL_NAME, "error": null})); }
                    VoiceEvent::Error { message } if !ready && message.contains("could not start") => set(serde_json::json!({"ready": false, "model": null, "error": format!("{message}. Download the voice models again, then restart Skyjet.")})),
                    _ => {}
                }
                // One bad event must not end listening until the next start.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| if matches!(e, VoiceEvent::Snap) { shell::snapped(&app) } else { rt.on_voice(e) }));
            }
        }
        Err(e) => {
            st.voice_started.store(false, Relaxed);
            set(serde_json::json!({"ready": false, "model": null, "error": format!("{e:#}")}));
            rt.say("notice", &format!("Voice is off: {e:#}. Typing works."));
        }
    }
}
