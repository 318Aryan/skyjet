//! Windows, tray and shortcuts.
use crate::App;
use anyhow::{Context, Result, bail};
use skyfall_core::{Rect, TaskState, ui::{Settings, UiEvent}};
use std::{sync::atomic::Ordering::Relaxed, time::Instant};
use tauri::{image::Image, webview::PageLoadEvent, Theme, AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri::{menu::{Menu, MenuItem}, tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent}};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect, IsWindowVisible, SHOW_WINDOW_CMD, SW_HIDE, SW_SHOW, HWND_TOPMOST, SW_SHOWNOACTIVATE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindow};

/// Until the page reports its real size. Mirrors `ui/src/bar.tsx`.
const WIDTH: f64 = 520.0;
const HEIGHT: f64 = 640.0;
const SPARE: [&str; 4] = ["Ctrl+Alt+K", "Ctrl+Alt+J", "Ctrl+Shift+Space", "Ctrl+Alt+F9"];
/// Longer than `BACK` and the fade after it in `ui/src/look.tsx`.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(330);
const LINGER: std::time::Duration = std::time::Duration::from_secs(4);

pub fn build(app: &AppHandle) -> Result<()> {
    WebviewWindowBuilder::new(app, "bar", WebviewUrl::App("index.html?w=bar".into()))
        .title("Skyfall").inner_size(WIDTH, HEIGHT).decorations(false).transparent(true).shadow(false)
        .always_on_top(true).skip_taskbar(true).resizable(false).maximizable(false).visible(false).build()?;

    follow_pointer(app);

    let menu = Menu::with_items(app, &[
        &MenuItem::with_id(app, "show", "Open Skyfall", true, None::<&str>)?,
        &MenuItem::with_id(app, "stop", "Stop everything", true, None::<&str>)?,
        &MenuItem::with_id(app, "settings", "Home and settings", true, None::<&str>)?,
        &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
    ])?;
    TrayIconBuilder::with_id("skyfall").icon(Image::from_bytes(include_bytes!("../icons/tray.png"))?).tooltip("Skyfall").menu(&menu).show_menu_on_left_click(false)
        .on_tray_icon_event(|t, e| if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e { show_bar(t.app_handle()) })
        .on_menu_event(|app, e| match e.id().as_ref() {
            "show" => show_bar(app),
            "stop" => app.state::<App>().rt.stop(),
            "settings" => if let Err(e) = open_settings(app) { tracing::error!("settings: {e:#}") },
            _ => quit(app)
        }).build(app)?;

    let st = app.state::<App>();
    let s = st.rt.settings();
    set_theme(app, &s.theme);
    let warn = |what: &str, keys: &str, e: anyhow::Error| { st.rt.say("notice", &format!("The {what} shortcut {keys} is not active: {e:#}. Choose another in Settings, Shortcuts.")); };
    if let Err(e) = register_open(app, &s.shortcut) { warn("open", &s.shortcut, e); }
    if let Err(e) = register_listen(app, &s.listen_shortcut) {
        // The keys Skyfall chose are taken on this PC, so choose others. Keys the user chose are never changed.
        let other = (s.listen_shortcut == Settings::default().listen_shortcut).then(|| SPARE.into_iter().find(|k| register_listen(app, k).is_ok())).flatten();
        match other {
            Some(k) => {
                st.rt.save_settings(Settings { listen_shortcut: k.into(), ..s.clone() })?;
                st.rt.say("notice", &format!("Another app uses {}, so press {k} to talk. You can change it in Settings, Shortcuts.", s.listen_shortcut));
            }
            None => warn("listening", &s.listen_shortcut, e),
        }
    }
    match stop_thread(app, &s.stop_shortcut) {
        Ok(t) => *st.stop.lock().unwrap_or_else(|p| p.into_inner()) = Some(t),
        Err(e) => warn("EMERGENCY STOP", &s.stop_shortcut, e),
    }
    if s.onboarded { show_bar(app); Ok(()) } else { open_setup(app) }
}

pub fn set_theme(app: &AppHandle, theme: &str) {
    app.set_theme(match theme { "light" => Some(Theme::Light), "dark" => Some(Theme::Dark), _ => None });
}

fn stop_thread(app: &AppHandle, keys: &str) -> Result<skyfall_win::hotkeys::StopThread> {
    let rt = app.state::<App>().rt.clone();
    skyfall_win::hotkeys::spawn_stop_thread(keys, move || {
        rt.halt();
        crate::agent::kill_all();
        // Everything below may take locks, so it must not run on the stop thread.
        let rt = rt.clone();
        std::thread::spawn(move || rt.after_emergency());
    })
}

pub fn quit(app: &AppHandle) {
    app.state::<App>().rt.halt();
    crate::agent::kill_all();
    crate::models::cancel();
    app.exit(0);
}

fn register_open(app: &AppHandle, keys: &str) -> Result<()> {
    app.global_shortcut().on_shortcut(keys, |app, _, e| {
        if e.state != ShortcutState::Pressed { return; }
        let t = Instant::now();
        toggle_bar(app);
        app.state::<App>().rt.metrics.record("shortcut", t.elapsed());
    }).map_err(taken)
}

/// Start and stop listening from anywhere, without taking the keyboard from the app in use.
fn register_listen(app: &AppHandle, keys: &str) -> Result<()> {
    app.global_shortcut().on_shortcut(keys, |app, _, e| {
        let t = Instant::now();
        let rt = app.state::<App>().rt.clone();
        let (down, hold) = (e.state == ShortcutState::Pressed, rt.settings().listen_mode == "hold");
        if !down && !hold { return; }
        if hold { rt.talk(down) } else { rt.set_listening(!rt.listening()) }
        if down { summon(app); rt.metrics.record("shortcut.listen", t.elapsed()); }
    }).map_err(taken)
}
/// Two claps start listening like the shortcut does.
pub fn snapped(app: &AppHandle) {
    let rt = &app.state::<App>().rt;
    if !rt.settings().voice.snap || rt.listening() { return; }
    rt.set_listening(true);
    summon(app);
}
fn taken(e: tauri_plugin_global_shortcut::Error) -> anyhow::Error {
    tracing::info!("shortcut: {e}");
    anyhow::anyhow!("another app is already using it")
}

pub fn check_shortcut(app: &AppHandle, s: &Settings, which: &str, keys: &str) -> Result<()> {
    use skyfall_win::hotkeys::{same_keys, unsuitable};
    if let Some(why) = unsuitable(keys) { bail!("{why}."); }
    for (name, what, used) in [("open", "opening Skyfall", &s.shortcut), ("listen", "listening", &s.listen_shortcut), ("stop", "the emergency stop", &s.stop_shortcut)] {
        if name != which && same_keys(keys, used) { bail!("{keys} is already used for {what}."); }
        if name == which && same_keys(keys, used) && shortcut_status(app)[which] == true { return Ok(()); }
    }
    // Claiming it for a moment is the only way to learn whether another app has it.
    app.global_shortcut().register(keys).map_err(|_| anyhow::anyhow!("{keys} is already used by another app."))?;
    app.global_shortcut().unregister(keys)?;
    Ok(())
}

pub fn shortcut_status(app: &AppHandle) -> serde_json::Value {
    let st = app.state::<App>();
    let s = st.rt.settings();
    let on = |k: &str| app.global_shortcut().is_registered(k);
    serde_json::json!({"open": on(&s.shortcut), "listen": on(&s.listen_shortcut), "stop": st.stop.lock().unwrap_or_else(|p| p.into_inner()).is_some()})
}

pub fn apply_shortcuts(app: &AppHandle, old: &Settings, new: &Settings) -> Result<()> {
    let st = app.state::<App>();
    type Register = fn(&AppHandle, &str) -> Result<()>;
    let changed: Vec<_> = [(&old.shortcut, &new.shortcut, register_open as Register), (&old.listen_shortcut, &new.listen_shortcut, register_listen)].into_iter().filter(|(was, now, _)| was != now).collect();
    let drop_keys = |keys: &[&String]| for k in keys { let _ = app.global_shortcut().unregister(k.as_str()); };
    let mut added = vec![];
    let r = (|| {
        for (_, now, register) in &changed { register(app, now).with_context(|| format!("{now} cannot be used"))?; added.push(*now); }
        let mut stop = st.stop.lock().unwrap_or_else(|p| p.into_inner());
        if old.stop_shortcut != new.stop_shortcut || stop.is_none() {
            // The old one stays active until the new one is registered.
            match stop_thread(app, &new.stop_shortcut) {
                Ok(t) => *stop = Some(t),
                // Taken by another app since the start, which was reported then; other settings can still be saved.
                Err(_) if old.stop_shortcut == new.stop_shortcut => {}
                Err(e) => return Err(e.context(format!("{} cannot be used for emergency stop", new.stop_shortcut))),
            }
        }
        Ok(())
    })();
    // The settings are saved only if all of them worked, so the keys must match either the old or the new ones completely.
    drop_keys(&if r.is_ok() { changed.iter().map(|c| c.0).collect::<Vec<_>>() } else { added });
    r
}

fn bar(app: &AppHandle) -> Option<WebviewWindow> { app.get_webview_window("bar") }

pub fn bar_visible(app: &AppHandle) -> bool { bar(app).is_some_and(|b| b.is_visible().unwrap_or(false)) }

fn toggle_bar(app: &AppHandle) {
    // A bar the talk key brought up does not have the keyboard yet: give it that before hiding it.
    if bar_visible(app) && !app.state::<App>().summoned.load(Relaxed) { hide_bar(app) } else { show_bar(app) }
}

/// Shows or hides the bar natively: Tauri's own `show` always takes the keyboard.
fn reveal(b: &WebviewWindow, how: SHOW_WINDOW_CMD) {
    match b.hwnd() { Ok(h) => { let _ = unsafe { ShowWindow(HWND(h.0), how) }; } Err(e) => tracing::error!("bar: {e}") }
}

pub fn show_bar(app: &AppHandle) {
    let Some(b) = bar(app) else { return };
    app.state::<App>().summoned.store(false, Relaxed);
    if !bar_visible(app) { place(app, &b); }
    // The first time Tauri has to do it, or it never lets the window have the keyboard.
    if app.state::<App>().shown.swap(true, Relaxed) { reveal(&b, SW_SHOW); } else { let _ = b.show(); }
    let _ = b.set_focus();
    let rt = app.state::<App>().rt.clone();
    rt.warm();
    // Opening the microphone takes a while; the bar must not wait for it.
    std::thread::spawn(move || if rt.settings().listen_when_shown && rt.voice.get().is_some() { rt.set_listening(true) });
}
/// Shows the bar while the keyboard stays with the app in use.
fn peek(app: &AppHandle) -> bool {
    let Some(b) = bar(app) else { return false };
    if bar_visible(app) { return false; }
    place(app, &b);
    reveal(&b, SW_SHOWNOACTIVATE);
    true
}
fn summon(app: &AppHandle) { if peek(app) { app.state::<App>().summoned.store(true, Relaxed); } }

pub fn hide_bar(app: &AppHandle) {
    app.state::<App>().summoned.store(false, Relaxed);
    if let Some(b) = bar(app) { reveal(&b, SW_HIDE); }
    let rt = app.state::<App>().rt.clone();
    std::thread::spawn(move || if rt.voice.get().is_some() { rt.set_listening(false) });
}
/// A bar that a shortcut brought up leaves once nothing is happening and its details are closed.
fn dismiss_later(app: &AppHandle) {
    let (app, n) = (app.clone(), app.state::<App>().changes.load(Relaxed));
    std::thread::spawn(move || {
        std::thread::sleep(LINGER);
        let st = app.state::<App>();
        // A card below the orb is the second part.
        let folded = st.hits.lock().unwrap_or_else(|p| p.into_inner()).len() < 2;
        if st.summoned.load(Relaxed) && st.changes.load(Relaxed) == n && folded { hide_bar(&app); }
    });
}

/// The bar's window is larger than what it draws, so that nothing jumps when the orb opens. Only the drawn parts may take
/// the mouse; everywhere else it goes to the app behind. The page hears of the pointer here, because a window that lets
/// the mouse through is not told when it leaves.
fn follow_pointer(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut over = None;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(25));
            let Some(b) = bar(&app) else { continue };
            let Ok(h) = b.hwnd() else { continue };
            let h = HWND(h.0);
            if !unsafe { IsWindowVisible(h) }.as_bool() { over = None; continue; }
            let mut p = POINT::default();
            // Fails while the PC is locked.
            if unsafe { GetCursorPos(&mut p) }.is_err() { continue; }
            let now = drawn(&app, h).iter().any(|r| r.contains(p.x, p.y));
            // Not in the middle of dragging the orb.
            if over == Some(now) || !now && unsafe { GetAsyncKeyState(0x01) } < 0 { continue; }
            over = Some(now);
            let _ = b.set_ignore_cursor_events(!now);
            let _ = b.emit_to("bar", "hover", now);
        }
    });
}
/// What the bar shows, on the desktop.
fn drawn(app: &AppHandle, h: HWND) -> Vec<Rect> {
    let mut w = RECT::default();
    if unsafe { GetWindowRect(h, &mut w) }.is_err() { return vec![]; }
    app.try_state::<App>().map(|st| st.hits.lock().unwrap_or_else(|p| p.into_inner()).iter().map(|r| Rect { x: r.x + w.left, y: r.y + w.top, ..*r }).collect()).unwrap_or_default()
}

/// Top centre of the monitor the pointer is on, unless the bar is already somewhere on that monitor.
fn place(app: &AppHandle, b: &WebviewWindow) {
    let Some(m) = app.cursor_position().ok().and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten()).or_else(|| app.primary_monitor().ok().flatten()) else { return };
    let placed = &app.state::<App>().placed;
    if placed.swap(true, Relaxed) && b.current_monitor().ok().flatten().is_some_and(|now| now.position() == m.position()) { return; }
    let (area, k) = (m.work_area(), m.scale_factor());
    let w = b.outer_size().map_or(WIDTH * k, |s| f64::from(s.width));
    let _ = b.set_position(PhysicalPosition::new(area.position.x + ((f64::from(area.size.width) - w) / 2.0) as i32, area.position.y));
}

/// The page's size in physical pixels, and the parts of it that are drawn. Keeps the middle where it is.
pub fn set_bar_parts(app: &AppHandle, width: u32, height: u32, parts: Vec<Rect>) -> Result<()> {
    *app.state::<App>().hits.lock().unwrap_or_else(|p| p.into_inner()) = parts;
    let b = bar(app).context("no bar")?;
    let (size, was) = (PhysicalSize::new(width.clamp(200, 3000), height.clamp(100, 4000)), b.outer_size()?);
    if size == was { return Ok(()); }
    let p = b.outer_position()?;
    b.set_size(size)?;
    b.set_position(PhysicalPosition::new(p.x + (was.width as i32 - size.width as i32) / 2, p.y))?;
    Ok(())
}

pub fn open_settings(app: &AppHandle) -> Result<()> { page(app, "settings", "Skyfall Home") }
pub fn open_setup(app: &AppHandle) -> Result<()> { hide_bar(app); page(app, "setup", "Set up Skyfall") }
/// Also runs when the user closes the setup window themselves.
pub fn setup_closed(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let rt = &app.state::<App>().rt;
        rt.rehearse(false);
        // The last step really listens.
        if rt.voice.get().is_some() { rt.set_listening(false); }
        show_bar(&app);
    });
}
pub fn close_setup(app: &AppHandle) { if let Some(w) = app.get_webview_window("setup") { let _ = w.destroy(); } }

fn page(app: &AppHandle, name: &str, title: &str) -> Result<()> {
    if let Some(w) = app.get_webview_window(name) { w.unminimize()?; w.show()?; w.set_focus()?; return Ok(()); }
    WebviewWindowBuilder::new(app, name, WebviewUrl::App(format!("index.html?w={name}").into()))
        .title(title).inner_size(920.0, 680.0).min_inner_size(680.0, 480.0).prevent_overflow().center()
        // Shown once it has something to show, so it never flashes white.
        .visible(false).on_page_load(|w, p| if p.event() == PageLoadEvent::Finished { let _ = w.show(); let _ = w.set_focus(); }).build()?;
    Ok(())
}

/// Runs before the event reaches the pages.
pub fn on_event(app: &AppHandle, e: &UiEvent) {
    if let UiEvent::State { state, listening, .. } = e && let Some(st) = app.try_state::<App>() {
        st.changes.fetch_add(1, Relaxed);
        if *state == TaskState::Idle && !listening && st.summoned.load(Relaxed) { dismiss_later(app); }
        if st.lit.swap(*listening, Relaxed) != *listening && let Some(t) = app.tray_by_id("skyfall") {
            let _ = t.set_icon(Image::from_bytes(if *listening { include_bytes!("../icons/tray-on.png") } else { include_bytes!("../icons/tray.png") }).ok());
            let _ = t.set_tooltip(Some(if *listening { "Skyfall is listening" } else { "Skyfall" }));
        }
    }
    match e {
        UiEvent::Approval { .. } => {
            // Shown without focus: a key the user is typing elsewhere must not answer it.
            peek(app);
        }
        UiEvent::State { state: TaskState::Preparing, .. } => if let Err(e) = overlays(app) { tracing::warn!("overlay: {e:#}") },
        UiEvent::Recording { seconds: 1.. } => if let Err(e) = overlays(app) { tracing::warn!("overlay: {e:#}") },
        UiEvent::State { .. } | UiEvent::Overlay { .. } | UiEvent::Recording { .. } if app.try_state::<App>().is_some_and(|a| a.rt.overlay_done()) => {
            // The page needs a moment to come back from what it moved in on.
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(SETTLE);
                if app.state::<App>().rt.overlay_done() { for (_, w) in overlay_windows(&app) { let _ = w.hide(); } }
            });
        }
        // Above the orb, which is in the picture that the view moves in on.
        UiEvent::Overlay { marks } if marks.iter().any(|m| m.shape == "box") => for (_, w) in overlay_windows(app) {
            if let Ok(h) = w.hwnd() { let _ = unsafe { SetWindowPos(HWND(h.0), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) }; }
        },
        _ => {}
    }
}

fn overlay_windows(app: &AppHandle) -> impl Iterator<Item = (String, WebviewWindow)> { app.webview_windows().into_iter().filter(|(l, _)| l.starts_with("overlay-")) }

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
    let shown = bar(app).filter(|b| b.is_visible().unwrap_or(true)).and_then(|b| b.hwnd().ok()).map(|h| drawn(app, HWND(h.0))).unwrap_or_default();
    ["settings", "setup"].iter().filter_map(|l| app.get_webview_window(l)).filter(|w| w.is_visible().unwrap_or(true)).filter_map(|w| {
        let (p, s) = (w.outer_position().ok()?, w.outer_size().ok()?);
        Some(Rect { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 })
    }).chain(shown).collect()
}

pub fn own_focused(app: &AppHandle) -> bool {
    app.webview_windows().values().any(|w| w.is_focused().unwrap_or(false))
}
