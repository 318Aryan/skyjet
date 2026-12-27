//! Windows, tray and shortcuts.
use crate::App;
use anyhow::{Context, Result};
use skyfall_core::{Rect, TaskState, ui::{Settings, UiEvent}};
use std::time::Instant;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri::{menu::{Menu, MenuItem}, tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent}};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Until the page reports its real size. Mirrors `ui/src/bar.tsx`.
const WIDTH: f64 = 592.0;
const BAR: f64 = 88.0;

pub fn build(app: &AppHandle) -> Result<()> {
    WebviewWindowBuilder::new(app, "bar", WebviewUrl::App("index.html?w=bar".into()))
        .title("Skyfall").inner_size(WIDTH, BAR).decorations(false).transparent(true).shadow(false)
        .always_on_top(true).skip_taskbar(true).resizable(false).maximizable(false).visible(false).build()?;

    let menu = Menu::with_items(app, &[
        &MenuItem::with_id(app, "show", "Open Skyfall", true, None::<&str>)?,
        &MenuItem::with_id(app, "stop", "Stop everything", true, None::<&str>)?,
        &MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?,
        &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
    ])?;
    TrayIconBuilder::new().icon(app.default_window_icon().context("no icon")?.clone()).tooltip("Skyfall").menu(&menu).show_menu_on_left_click(false)
        .on_tray_icon_event(|t, e| if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e { show_bar(t.app_handle()) })
        .on_menu_event(|app, e| match e.id().as_ref() {
            "show" => show_bar(app),
            "stop" => app.state::<App>().rt.stop(),
            "settings" => if let Err(e) = open_settings(app) { tracing::error!("settings: {e:#}") },
            _ => { app.state::<App>().rt.halt(); crate::claude::kill_all(); app.exit(0) }
        }).build(app)?;

    let st = app.state::<App>();
    let s = st.rt.settings();
    if let Err(e) = register_open(app, &s.shortcut) { st.rt.say("notice", &format!("The shortcut {} is not available: {e:#}. Choose another in Settings.", s.shortcut)); }
    match stop_thread(app, &s.stop_shortcut) {
        Ok(t) => *st.stop.lock().unwrap_or_else(|p| p.into_inner()) = Some(t),
        Err(e) => { st.rt.say("notice", &format!("The emergency stop shortcut {} is NOT active: {e:#}. Choose another in Settings.", s.stop_shortcut)); }
    }
    show_bar(app);
    Ok(())
}

fn stop_thread(app: &AppHandle, keys: &str) -> Result<skyfall_win::hotkeys::StopThread> {
    let rt = app.state::<App>().rt.clone();
    skyfall_win::hotkeys::spawn_stop_thread(keys, move || {
        rt.halt();
        crate::claude::kill_all();
        // Everything below may take locks, so it must not run on the stop thread.
        let rt = rt.clone();
        std::thread::spawn(move || rt.after_emergency());
    })
}
pub fn stop_ok(a: &App) -> bool { a.stop.lock().unwrap_or_else(|p| p.into_inner()).is_some() }

fn register_open(app: &AppHandle, keys: &str) -> Result<()> {
    app.global_shortcut().on_shortcut(keys, |app, _, e| {
        if e.state != ShortcutState::Pressed { return; }
        let t = Instant::now();
        toggle_bar(app);
        app.state::<App>().rt.metrics.record("shortcut", t.elapsed());
    }).map_err(Into::into)
}

pub fn apply_shortcuts(app: &AppHandle, old: &Settings, new: &Settings) -> Result<()> {
    let st = app.state::<App>();
    let mut stop = st.stop.lock().unwrap_or_else(|p| p.into_inner());
    if old.stop_shortcut != new.stop_shortcut || stop.is_none() {
        // The old one stays active until the new one is registered.
        *stop = Some(stop_thread(app, &new.stop_shortcut).with_context(|| format!("{} cannot be used for emergency stop", new.stop_shortcut))?);
    }
    if old.shortcut != new.shortcut {
        register_open(app, &new.shortcut).with_context(|| format!("{} is taken by another app or not valid", new.shortcut))?;
        let _ = app.global_shortcut().unregister(old.shortcut.as_str());
    }
    Ok(())
}

fn bar(app: &AppHandle) -> Option<WebviewWindow> { app.get_webview_window("bar") }

pub fn bar_visible(app: &AppHandle) -> bool { bar(app).is_some_and(|b| b.is_visible().unwrap_or(false)) }

fn toggle_bar(app: &AppHandle) {
    match bar(app) { Some(b) if b.is_visible().unwrap_or(false) => hide_bar(app), _ => show_bar(app) }
}

pub fn show_bar(app: &AppHandle) {
    let Some(b) = bar(app) else { return };
    if !b.is_visible().unwrap_or(false) { place(app, &b); }
    let _ = b.show();
    let _ = b.set_focus();
    let rt = app.state::<App>().rt.clone();
    // Opening the microphone takes a while; the bar must not wait for it.
    std::thread::spawn(move || if rt.settings().listen_on_open && rt.voice.get().is_some() { rt.set_listening(true) });
}
pub fn hide_bar(app: &AppHandle) {
    if let Some(b) = bar(app) { let _ = b.hide(); }
    let rt = app.state::<App>().rt.clone();
    std::thread::spawn(move || if rt.voice.get().is_some() { rt.set_listening(false) });
}

/// Top centre of the monitor the pointer is on, unless the bar is already somewhere on that monitor.
fn place(app: &AppHandle, b: &WebviewWindow) {
    let Some(m) = app.cursor_position().ok().and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten()).or_else(|| app.primary_monitor().ok().flatten()) else { return };
    let placed = &app.state::<App>().placed;
    if placed.swap(true, std::sync::atomic::Ordering::Relaxed) && b.current_monitor().ok().flatten().is_some_and(|now| now.position() == m.position()) { return; }
    let (p, s, k) = (m.position(), m.size(), m.scale_factor());
    let w = b.outer_size().map_or(WIDTH * k, |s| f64::from(s.width));
    let _ = b.set_position(PhysicalPosition::new(p.x + ((f64::from(s.width) - w) / 2.0) as i32, p.y + (f64::from(s.height) * 0.1) as i32));
}

pub fn set_bar_size(app: &AppHandle, width: u32, height: u32) -> Result<()> {
    bar(app).context("no bar")?.set_size(PhysicalSize::new(width.clamp(200, 3000), height.clamp(40, 4000)))?;
    Ok(())
}

pub fn open_settings(app: &AppHandle) -> Result<()> {
    if let Some(w) = app.get_webview_window("settings") { w.unminimize()?; w.show()?; w.set_focus()?; return Ok(()); }
    WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("index.html?w=settings".into()))
        .title("Skyfall Settings").inner_size(860.0, 640.0).min_inner_size(640.0, 480.0).build()?;
    Ok(())
}

/// Runs before the event reaches the pages.
pub fn on_event(app: &AppHandle, e: &UiEvent) {
    match e {
        UiEvent::Approval { .. } => {
            // Shown without focus: a key the user is typing elsewhere must not answer it.
            if let Some(b) = bar(app) { if !b.is_visible().unwrap_or(false) { place(app, &b); } let _ = b.show(); }
        }
        UiEvent::State { state: TaskState::Preparing, .. } => if let Err(e) = overlays(app) { tracing::warn!("overlay: {e:#}") },
        UiEvent::State { state, .. } if state.terminal() || *state == TaskState::Idle => {
            for (l, w) in app.webview_windows() { if l.starts_with("overlay-") { let _ = w.hide(); } }
        }
        _ => {}
    }
}

/// One click-through window per monitor, created the first time Claude works.
fn overlays(app: &AppHandle) -> Result<()> {
    for (n, m) in app.available_monitors()?.iter().enumerate() {
        let label = format!("overlay-{n}");
        let w = match app.get_webview_window(&label) {
            Some(w) => w,
            None => {
                let w = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("index.html?w=overlay".into()))
                    .title("Skyfall Overlay").decorations(false).transparent(true).shadow(false).always_on_top(true).skip_taskbar(true)
                    .focused(false).focusable(false).resizable(false).visible(false)
                    // Keeps Skyfall's own marks out of the screenshots Claude sees.
                    .content_protected(true).build()?;
                w.set_ignore_cursor_events(true)?;
                w
            }
        };
        w.set_position(*m.position())?;
        w.set_size(*m.size())?;
        w.show()?;
    }
    Ok(())
}

pub fn own_rects(app: &AppHandle) -> Vec<Rect> {
    ["bar", "settings"].iter().filter_map(|l| app.get_webview_window(l)).filter(|w| w.is_visible().unwrap_or(true)).filter_map(|w| {
        let (p, s) = (w.outer_position().ok()?, w.outer_size().ok()?);
        Some(Rect { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 })
    }).collect()
}

pub fn own_focused(app: &AppHandle) -> bool {
    app.webview_windows().values().any(|w| w.is_focused().unwrap_or(false))
}
