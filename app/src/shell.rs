//! Windows, tray and shortcuts.
use crate::App;
use anyhow::{Context, Result, bail};
use skyfall_core::{Rect, TaskState, ui::{Settings, UiEvent}, lock};
use std::{sync::{Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, time::{Duration, Instant}};
use tauri::{image::Image, webview::PageLoadEvent, Theme, AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri::{menu::{Menu, MenuItem}, tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent}};
use skyfall_win::taskbar::Press;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TRANSPARENT, GW_HWNDNEXT, GetClassNameW, GetCursorPos, GetSystemMetrics, GetWindow, GetWindowRect, HWND_BOTTOM, IsIconic, IsWindowVisible, SHOW_WINDOW_CMD, SW_HIDE, SW_SHOW, HWND_TOPMOST, SM_SWAPBUTTON, SW_SHOWNOACTIVATE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow};

/// Until the page reports its real size. Mirrors `ui/src/bar.tsx`.
const WIDTH: f64 = 640.0;
const HEIGHT: f64 = 1200.0;
/// How long the orb takes to leave. Mirrors `vanish` in `ui/src/style.css`.
const VANISH: Duration = Duration::from_millis(260);
/// From the middle of the orb to where the screen may end.
const ORB: f64 = 31.0;
const SPARE: [&str; 4] = ["Ctrl+Alt+K", "Ctrl+Alt+J", "Ctrl+Shift+Space", "Ctrl+Alt+F9"];
/// Longer than `BACK` and the fade after it in `ui/src/look.tsx`.
const SETTLE: Duration = Duration::from_millis(330);
/// The pointer is back in the orb long before this, unless its page hangs.
const RETURN: Duration = Duration::from_millis(2500);
/// Time for a quick command to click.
const QUICK: Duration = Duration::from_millis(1500);
const LINGER: Duration = Duration::from_secs(4);

pub fn build(app: &AppHandle) -> Result<()> {
    WebviewWindowBuilder::new(app, "bar", WebviewUrl::App("index.html?w=bar".into())).data_directory(app.state::<App>().data.clone())
        .title("Skyjet").inner_size(WIDTH, HEIGHT)
        // Windows would otherwise make it no higher than the screen.
        .max_inner_size(3000.0, 4000.0).decorations(false).transparent(true).shadow(false)
        .always_on_top(true).skip_taskbar(true).resizable(false).maximizable(false).visible(false).build()?;

    follow_pointer(app);

    let menu = Menu::with_items(app, &[
        &MenuItem::with_id(app, "show", "Open Skyjet", true, None::<&str>)?,
        &MenuItem::with_id(app, "stop", "Stop everything", true, None::<&str>)?,
        &MenuItem::with_id(app, "settings", "Home and settings", true, None::<&str>)?,
        &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
    ])?;
    TrayIconBuilder::with_id("skyfall").icon(Image::from_bytes(include_bytes!("../icons/tray.png"))?).tooltip("Skyjet").menu(&menu).show_menu_on_left_click(false)
        .on_tray_icon_event(|t, e| if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e { show_bar(t.app_handle()) })
        .on_menu_event(|app, e| match e.id().as_ref() {
            "show" => show_bar(app),
            "stop" => app.state::<App>().rt.stop(),
            "settings" => if let Err(e) = open_settings(app) { tracing::error!("settings: {e:#}") },
            _ => quit(app)
        }).build(app)?;

    let st = app.state::<App>();
    let s = st.rt.settings();
    let a = app.clone();
    match skyfall_win::taskbar::button("Skyjet Home", move |p| {
        // Not on the button's own thread, which has to go on answering Windows.
        let a = a.clone();
        std::thread::spawn(move || match p {
            Press::Open => if let Err(e) = open_settings(&a) { tracing::error!("settings: {e:#}") },
            Press::Close => quit(&a),
        });
    }) {
        Ok(b) => { let _ = st.taskbar.set(b); in_taskbar(app, true); }
        Err(e) => tracing::warn!("taskbar: {e:#}"),
    }
    set_theme(app, &s.theme);
    let warn = |what: &str, keys: &str, e: anyhow::Error| { st.rt.say("notice", &format!("The {what} shortcut {keys} is not active: {e:#}. Choose another in Settings, Shortcuts.")); };
    if let Err(e) = register_listen(app, &s.listen_shortcut) {
        // The keys Skyjet chose are taken on this PC, so choose others. Keys the user chose are never changed.
        let other = (s.listen_shortcut == Settings::default().listen_shortcut).then(|| SPARE.into_iter().find(|k| register_listen(app, k).is_ok())).flatten();
        match other {
            Some(k) => {
                st.rt.save_settings(Settings { listen_shortcut: k.into(), ..s.clone() })?;
                st.rt.say("notice", &format!("Another app uses {}, so press {k} to talk. You can change it in Settings, Shortcuts.", s.listen_shortcut));
            }
            None => warn("listening", &s.listen_shortcut, e),
        }
    }
    // After the talk keys, which come first when spare ones are handed out.
    if let Err(e) = register_open(app, &s.shortcut) {
        match (s.shortcut == Settings::default().shortcut).then(|| SPARE.into_iter().find(|k| register_open(app, k).is_ok())).flatten() {
            Some(k) => {
                st.rt.save_settings(Settings { shortcut: k.into(), ..st.rt.settings() })?;
                st.rt.say("notice", &format!("Another app uses {}, so press {k} to open Skyjet. You can change it in Settings, Shortcuts.", s.shortcut));
            }
            None => warn("open", &s.shortcut, e),
        }
    }
    match stop_thread(app, &s.stop_shortcut) {
        Ok(t) => *lock(&st.stop) = Some(t),
        Err(e) => warn("EMERGENCY STOP", &s.stop_shortcut, e),
    }
    // `--setup` shows the first start again.
    if s.onboarded && !std::env::args().any(|a| a == "--setup") {
        show_bar(app);
        prepare(app);
        // The orb's page is still loading and would not hear the first one.
        let app = app.clone();
        std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(1200)); if bar_visible(&app) { chime(&app, "appear"); } });
        Ok(())
    } else { open_setup(app) }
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
    chime(app, if bar_visible(app) { "vanish" } else { "close" });
    let app = app.clone();
    std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(450)); app.exit(0); });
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
        // Switching off finishes what was just said.
        rt.talk(if hold { down } else { !rt.listening() });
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
    for (name, what, used) in [("open", "opening Skyjet", &s.shortcut), ("listen", "listening", &s.listen_shortcut), ("stop", "the emergency stop", &s.stop_shortcut)] {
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
    serde_json::json!({"open": on(&s.shortcut), "listen": on(&s.listen_shortcut), "stop": lock(&st.stop).is_some()})
}

pub fn apply_shortcuts(app: &AppHandle, old: &Settings, new: &Settings) -> Result<()> {
    let st = app.state::<App>();
    type Register = fn(&AppHandle, &str) -> Result<()>;
    let changed: Vec<_> = [(&old.shortcut, &new.shortcut, register_open as Register), (&old.listen_shortcut, &new.listen_shortcut, register_listen)].into_iter().filter(|(was, now, _)| was != now).collect();
    let drop_keys = |keys: &[&String]| for k in keys { let _ = app.global_shortcut().unregister(k.as_str()); };
    let mut added = vec![];
    let r = (|| {
        for (_, now, register) in &changed { register(app, now).with_context(|| format!("{now} cannot be used"))?; added.push(*now); }
        let mut stop = lock(&st.stop);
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

/// The orb is on its way out: still there, but as good as gone.
static GOING: AtomicBool = AtomicBool::new(false);
fn bar_visible(app: &AppHandle) -> bool { !GOING.load(Relaxed) && bar(app).is_some_and(|b| b.is_visible().unwrap_or(false)) }

fn toggle_bar(app: &AppHandle) {
    // A bar the talk key brought up does not have the keyboard yet: give it that before hiding it.
    if bar_visible(app) && !app.state::<App>().summoned.load(Relaxed) { hide_bar(app) } else { show_bar(app) }
}

/// The orb's page plays it, because that one is always there.
fn chime(app: &AppHandle, what: &str) { let _ = app.emit("chime", what); }

/// Shows or hides the bar natively: Tauri's own `show` always takes the keyboard.
fn reveal(b: &WebviewWindow, how: SHOW_WINDOW_CMD) {
    match b.hwnd() { Ok(h) => { let _ = unsafe { ShowWindow(HWND(h.0), how) }; } Err(e) => tracing::error!("bar: {e}") }
}

pub fn show_bar(app: &AppHandle) {
    let Some(b) = bar(app) else { return };
    app.state::<App>().summoned.store(false, Relaxed);
    if !bar_visible(app) { place(app, &b); chime(app, "appear"); }
    GOING.store(false, Relaxed);
    // The first time Tauri has to do it, or it never lets the window have the keyboard.
    if app.state::<App>().shown.swap(true, Relaxed) { reveal(&b, SW_SHOW); } else { let _ = b.show(); }
    let _ = b.set_focus();
    app.state::<App>().rt.warm();
}
/// Shows the bar while the keyboard stays with the app in use.
fn peek(app: &AppHandle) -> bool {
    let Some(b) = bar(app) else { return false };
    if bar_visible(app) { return false; }
    place(app, &b);
    chime(app, "appear");
    GOING.store(false, Relaxed);
    reveal(&b, SW_SHOWNOACTIVATE);
    true
}
fn summon(app: &AppHandle) { if peek(app) { app.state::<App>().summoned.store(true, Relaxed); } }

pub fn hide_bar(app: &AppHandle) {
    app.state::<App>().summoned.store(false, Relaxed);
    if bar_visible(app) && let Some(b) = bar(app) {
        GOING.store(true, Relaxed);
        chime(app, "vanish");
        std::thread::spawn(move || {
            std::thread::sleep(VANISH);
            if GOING.swap(false, Relaxed) { reveal(&b, SW_HIDE); }
        });
    }
    let rt = app.state::<App>().rt.clone();
    std::thread::spawn(move || rt.set_listening(false));
}
/// A bar that a shortcut brought up leaves once nothing is happening and its details are closed.
fn dismiss_later(app: &AppHandle) {
    let (app, n) = (app.clone(), app.state::<App>().changes.load(Relaxed));
    std::thread::spawn(move || loop {
        std::thread::sleep(LINGER);
        let st = app.state::<App>();
        if !st.summoned.load(Relaxed) || st.changes.load(Relaxed) != n { return; }
        // The orb, its cross and the pill; a card is the fourth part.
        let folded = lock(&st.hits).len() < 4;
        // An answer is still being read: look again later.
        if folded { return hide_bar(&app); }
    });
}

/// The bar's window is larger than what it draws, so that nothing jumps when the orb opens. Only the drawn parts may take
/// the mouse; everywhere else it goes to the app behind. The page hears of the pointer here, because a window that lets
/// the mouse through is not told when it leaves.
fn follow_pointer(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let (mut over, mut room, mut turn) = (None, None, 0u32);
        loop {
            std::thread::sleep(Duration::from_millis(25));
            let Some(b) = bar(&app) else { continue };
            let Ok(h) = b.hwnd() else { continue };
            let h = HWND(h.0);
            if !unsafe { IsWindowVisible(h) }.as_bool() { over = None; continue; }
            turn = turn.wrapping_add(1);
            // A monitor may have gone, or changed its size.
            if turn % 80 == 0 && !pressed() {
                let areas = areas(&app);
                let now = middle(h).and_then(|c| Some((c, rest(c, margin(h)?, &areas)?)));
                if let Some((c, (to, area))) = now && (c != to || room != Some(area)) { room = Some(area); if let Some(r) = seat(h, c, None, &areas) { let _ = b.emit_to("bar", "room", r); } }
            }
            let mut p = POINT::default();
            // Fails while the PC is locked.
            if unsafe { GetCursorPos(&mut p) }.is_err() { continue; }
            let now = !passing(&app) && drawn(&app, h).iter().any(|r| r.contains(p.x, p.y));
            // Not in the middle of dragging the orb.
            if over == Some(now) || !now && pressed() { continue; }
            over = Some(now);
            let _ = b.set_ignore_cursor_events(!now);
            let _ = b.emit_to("bar", "hover", now);
        }
    });
}
/// A step needs a spot under the bar: it stays in view, but the mouse goes to the app behind it. Not while the user is asked
/// something or has taken over, nor afterwards until the next such step, so that the bar can always be used by hand. A quick command only has the first moment.
fn passing(app: &AppHandle) -> bool {
    app.try_state::<App>().is_some_and(|st| lets_through(&mut lock(&st.aside), st.rt.users_turn(), st.rt.acting()))
}
fn lets_through(aside: &mut Option<Instant>, users_turn: bool, acting: bool) -> bool {
    aside.take_if(|since| users_turn || !acting && since.elapsed() >= QUICK);
    aside.is_some()
}
/// What the bar shows, on the desktop.
fn drawn(app: &AppHandle, h: HWND) -> Vec<Rect> {
    let Some(w) = frame(h) else { return vec![] };
    app.try_state::<App>().map(|st| lock(&st.hits).iter().map(|r| Rect { x: r.x + w.x, y: r.y + w.y, ..*r }).collect()).unwrap_or_default()
}

/// Whether the main mouse button is down. `GetAsyncKeyState` does not know of swapped buttons.
fn pressed() -> bool { unsafe { GetAsyncKeyState(i32::from(if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON.0 } else { VK_LBUTTON.0 })) < 0 } }

/// How far the screen goes on around the middle of the orb, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Room { left: i32, right: i32, top: i32, bottom: i32 }

fn room((x, y): (i32, i32), a: Rect) -> Room { Room { left: x - a.x, right: a.x + a.w - x, top: y - a.y, bottom: a.y + a.h - y } }
fn areas(app: &AppHandle) -> Vec<Rect> {
    app.available_monitors().unwrap_or_default().iter().map(|m| { let a = m.work_area(); Rect { x: a.position.x, y: a.position.y, w: a.size.width as i32, h: a.size.height as i32 } }).collect()
}
/// The place nearest to `p` that is at least `margin` inside a work area, and that area.
fn rest((x, y): (i32, i32), margin: i32, areas: &[Rect]) -> Option<((i32, i32), Rect)> {
    let within = |v: i32, from: i32, size: i32| v.min(from + size - margin).max(from + margin);
    areas.iter().map(|a| ((within(x, a.x, a.w), within(y, a.y, a.h)), *a)).min_by_key(|((u, v), _)| i64::from(u - x).pow(2) + i64::from(v - y).pow(2))
}
fn frame(h: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.ok()?;
    Some(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
}
/// The middle of the bar's window, where the orb is.
fn middle(h: HWND) -> Option<(i32, i32)> { frame(h).map(|r| r.center()) }
/// The page is `WIDTH` wide whatever the scale of the screen and of its text.
fn margin(h: HWND) -> Option<i32> { frame(h).map(|r| (ORB * f64::from(r.w) / WIDTH).ceil() as i32) }

/// Puts the orb as near to `p` as the screens allow. The window around it may hang over their edges.
fn seat(h: HWND, p: (i32, i32), size: Option<(i32, i32)>, areas: &[Rect]) -> Option<Room> {
    let mut around = None;
    // A monitor of another scale resizes the window as it arrives, so its middle is set again.
    for _ in 0..3 {
        let now = frame(h)?;
        let (w, t) = size.filter(|_| around.is_none()).unwrap_or((now.w, now.h));
        let (c, area) = rest(p, (ORB * f64::from(w) / WIDTH).ceil() as i32, areas)?;
        let to = Rect { x: c.0 - w / 2, y: c.1 - t / 2, w, h: t };
        around = Some(room(c, area));
        if to == now { break; }
        if let Err(e) = unsafe { SetWindowPos(h, None, to.x, to.y, to.w, to.h, SWP_NOZORDER | SWP_NOACTIVATE) } { tracing::warn!("bar: {e}"); break; }
    }
    around
}

/// Top centre of the monitor the pointer is on, unless the orb is already somewhere on that monitor.
fn place(app: &AppHandle, b: &WebviewWindow) {
    let Ok(h) = b.hwnd() else { return };
    let (h, areas, mut p) = (HWND(h.0), areas(app), POINT::default());
    let _ = unsafe { GetCursorPos(&mut p) };
    let Some(at) = middle(h) else { return };
    let (Some((_, here)), Some((_, now))) = (rest((p.x, p.y), 0, &areas), rest(at, 0, &areas)) else { return };
    let stay = app.state::<App>().placed.swap(true, Relaxed) && here == now;
    if let Some(r) = seat(h, if stay { at } else { (here.center().0, here.y) }, None, &areas) { let _ = b.emit_to("bar", "room", r); }
}

/// The orb follows the mouse until the button is let go. Windows' own dragging would not let the window hang over the top of the screen.
pub fn drag_bar(app: &AppHandle) {
    let Some(b) = bar(app) else { return };
    let (areas, mut p) = (areas(app), POINT::default());
    let Ok(h) = b.hwnd() else { return };
    let h = HWND(h.0);
    let Some(at) = middle(h) else { return };
    if unsafe { GetCursorPos(&mut p) }.is_err() { return; }
    let (dx, dy, mut last) = (at.0 - p.x, at.1 - p.y, p);
    while pressed() {
        if unsafe { GetCursorPos(&mut p) }.is_ok() && p != last {
            last = p;
            if let Some(r) = seat(h, (p.x + dx, p.y + dy), None, &areas) { let _ = b.emit_to("bar", "room", r); }
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

/// The page's size in physical pixels, and the parts of it that are drawn: the orb comes first. Keeps the middle where it is.
pub fn set_bar_parts(app: &AppHandle, width: u32, height: u32, parts: Vec<Rect>) -> Result<Room> {
    *lock(&app.state::<App>().hits) = parts;
    let h = HWND(bar(app).context("no bar")?.hwnd()?.0);
    let (size, was, areas) = ((width.clamp(200, 3000) as i32, height.clamp(100, 4000) as i32), frame(h).context("no bar")?, areas(app));
    let (_, area) = rest(was.center(), 0, &areas).context("no monitor")?;
    if size == (was.w, was.h) { return Ok(room(was.center(), area)); }
    seat(h, was.center(), Some(size), &areas).context("no monitor")
}

/// Where the AI's pointer comes from and returns to. Every page hears it, because the orb is hollow meanwhile.
fn tell_trip(app: &AppHandle) {
    let st = app.state::<App>();
    let at = bar(app).and_then(|b| b.hwnd().ok()).map(|h| HWND(h.0)).filter(|h| unsafe { IsWindowVisible(*h) }.as_bool()).and_then(|h| drawn(app, h).first().map(Rect::center));
    let _ = app.emit("trip", serde_json::json!({"trip": st.trip.load(Relaxed), "out": st.out.load(Relaxed), "at": at}));
}
/// The pointer is back in the orb. An older trip's end says nothing about the present one.
pub fn landed(app: &AppHandle, trip: u64) {
    let st = app.state::<App>();
    if st.trip.load(Relaxed) == trip && st.out.swap(false, Relaxed) { tell_trip(app); }
}
/// Hides the overlay once its view has come back and its pointer is in the orb, or after a while if the page hangs.
fn hide_overlays(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let st = app.state::<App>();
        let trip = st.trip.load(Relaxed);
        std::thread::sleep(SETTLE);
        let end = Instant::now() + RETURN;
        while st.out.load(Relaxed) && st.rt.overlay_done() && Instant::now() < end { std::thread::sleep(Duration::from_millis(20)); }
        if st.trip.load(Relaxed) != trip || !st.rt.overlay_done() { return; }
        landed(&app, trip);
        for (_, w) in overlay_windows(&app) { let _ = w.hide(); }
        // It set off again just now.
        if st.trip.load(Relaxed) != trip { let _ = overlays(&app, true); }
    });
}

pub fn open_settings(app: &AppHandle) -> Result<()> { page(app, "settings", "Skyjet Home") }
pub fn open_setup(app: &AppHandle) -> Result<()> { hide_bar(app); page(app, "setup", "Set up Skyjet") }
/// The window may be closed in the middle of the voice training, which would leave Skyjet deaf to requests, and then open to every voice.
fn end_training(app: &AppHandle) {
    let a = app.state::<App>();
    if let Some(v) = a.voice.get() { v.train(false) }
    a.rt.rehearse(false);
}
/// A page that is open has a button of its own.
fn in_taskbar(app: &AppHandle, on: bool) { if let Some(b) = app.state::<App>().taskbar.get() { b.show(on) } }
pub fn settings_closed(app: &AppHandle) {
    in_taskbar(app, true);
    chime(app, "close");
    let app = app.clone();
    std::thread::spawn(move || end_training(&app));
}
/// Also runs when the user closes the setup window themselves.
pub fn setup_closed(app: &AppHandle) {
    in_taskbar(app, true);
    let app = app.clone();
    std::thread::spawn(move || {
        end_training(&app);
        let rt = &app.state::<App>().rt;
        // The last step really listens.
        rt.set_listening(false);
        show_bar(&app);
        prepare(&app);
    });
}
pub fn close_setup(app: &AppHandle) { if let Some(w) = app.get_webview_window("setup") { let _ = w.destroy(); } }

fn page(app: &AppHandle, name: &str, title: &str) -> Result<()> {
    if let Some(w) = app.get_webview_window(name) { w.unminimize()?; w.show()?; w.set_focus()?; return Ok(()); }
    WebviewWindowBuilder::new(app, name, WebviewUrl::App(format!("index.html?w={name}").into())).data_directory(app.state::<App>().data.clone())
        .title(title).inner_size(920.0, 680.0).min_inner_size(680.0, 480.0).prevent_overflow().center()
        // Shown once it has something to show, so it never flashes white.
        .visible(false).on_page_load(|w, p| if p.event() == PageLoadEvent::Finished {
            let _ = w.show();
            let _ = w.set_focus();
            in_taskbar(w.app_handle(), false);
            // The first start has a sound of its own.
            if w.label() != "setup" { chime(w.app_handle(), "open"); }
        }).build()?;
    Ok(())
}

/// Runs before the event reaches the pages.
pub fn on_event(app: &AppHandle, e: &UiEvent) {
    if let UiEvent::State { state, listening, .. } = e && let Some(st) = app.try_state::<App>() {
        st.changes.fetch_add(1, Relaxed);
        if *state == TaskState::Idle && !listening && st.summoned.load(Relaxed) { dismiss_later(app); }
        if st.lit.swap(*listening, Relaxed) != *listening && let Some(t) = app.tray_by_id("skyfall") {
            let _ = t.set_icon(Image::from_bytes(if *listening { include_bytes!("../icons/tray-on.png") } else { include_bytes!("../icons/tray.png") }).ok());
            let _ = t.set_tooltip(Some(if *listening { "Skyjet is listening" } else { "Skyjet" }));
        }
    }
    let goes = match e { UiEvent::Pointer { .. } => true, UiEvent::Overlay { marks } => marks.iter().any(|m| m.shape == "box"), _ => false };
    if let Some(st) = app.try_state::<App>() {
        if goes { st.trip.fetch_add(1, Relaxed); st.out.store(true, Relaxed); }
        // The orb may have been moved since.
        if goes || st.out.load(Relaxed) && matches!(e, UiEvent::State { .. } | UiEvent::Overlay { .. }) { tell_trip(app); }
    }
    // Tasks do not get Skyjet's own pages in their pictures, but the user's screenshots do.
    if let UiEvent::State { state, .. } = e {
        let working = !matches!(state, TaskState::Idle | TaskState::Listening | TaskState::Completed | TaskState::Failed | TaskState::Cancelled);
        for w in pages(app) { let _ = w.set_content_protected(working); }
    }
    match e {
        // Behind the other windows, where the user still finds it, so that the step reaches the app it is meant for.
        UiEvent::Aside => {
            if let Some(st) = app.try_state::<App>() { *lock(&st.aside) = Some(Instant::now()); }
            for w in pages(app) { if let Ok(h) = w.hwnd() { let _ = unsafe { SetWindowPos(HWND(h.0), Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) }; } }
        }
        UiEvent::Approval { .. } => {
            // Shown without focus: a key the user is typing elsewhere must not answer it.
            peek(app);
        }
        UiEvent::State { state: TaskState::Preparing, .. } | UiEvent::Recording { seconds: 1.. } => if let Err(e) = overlays(app, true) { tracing::warn!("overlay: {e:#}") },
        // A quick command points without having said that it prepares.
        UiEvent::Pointer { .. } => { if let Err(e) = overlays(app, true) { tracing::warn!("overlay: {e:#}") } hide_overlays(app); }
        UiEvent::State { .. } | UiEvent::Overlay { .. } | UiEvent::Recording { .. } if app.try_state::<App>().is_some_and(|a| a.rt.overlay_done()) => hide_overlays(app),
        // Above the orb, which is in the picture that the view moves in on.
        UiEvent::Overlay { marks } if marks.iter().any(|m| m.shape == "box") => for (_, w) in overlay_windows(app) {
            if let Ok(h) = w.hwnd() { let _ = unsafe { SetWindowPos(HWND(h.0), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) }; }
        },
        _ => {}
    }
}

fn pages(app: &AppHandle) -> impl Iterator<Item = WebviewWindow> { ["settings", "setup"].into_iter().filter_map(|l| app.get_webview_window(l)) }

/// Nothing that can be seen is behind it but the desktop. A window that is minimized later lands there too, and so do empty ones of consoles.
fn hindmost(h: HWND) -> bool {
    let mut next = h;
    while let Ok(n) = unsafe { GetWindow(next, GW_HWNDNEXT) } {
        let mut class = [0u16; 16];
        let len = unsafe { GetClassNameW(n, &mut class) }.max(0) as usize;
        let mut r = RECT::default();
        let seen = unsafe { IsWindowVisible(n).as_bool() && !IsIconic(n).as_bool() && GetWindowRect(n, &mut r).is_ok() } && r.right > r.left && r.bottom > r.top;
        if seen && !matches!(String::from_utf16_lossy(&class[..len]).as_str(), "Progman" | "WorkerW") { return false; }
        next = n;
    }
    true
}

fn overlay_windows(app: &AppHandle) -> impl Iterator<Item = (String, WebviewWindow)> { app.webview_windows().into_iter().filter(|(l, _)| l.starts_with("overlay-")) }

/// Loads the overlay's pages while nothing happens, so that the first movement is not lost on a page that is still loading.
fn prepare(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        let r = overlays(&app, false);
        let st = app.state::<App>();
        // Work that began meanwhile was turned away at the lock.
        let r = r.and_then(|()| if st.out.load(Relaxed) || !st.rt.overlay_done() { overlays(&app, true) } else { Ok(()) });
        if let Err(e) = r { tracing::warn!("overlay: {e:#}"); }
    });
}

/// One click-through window per monitor.
fn overlays(app: &AppHandle, show: bool) -> Result<()> {
    // Never waits: the main thread may be here, and building a window needs it.
    static ONE: Mutex<()> = Mutex::new(());
    let Ok(_one) = ONE.try_lock() else { return Ok(()) };
    for (n, m) in app.available_monitors()?.iter().enumerate() {
        let label = format!("overlay-{n}");
        let w = match app.get_webview_window(&label) {
            Some(w) => w,
            None => {
                let w = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("index.html?w=overlay".into())).data_directory(app.state::<App>().data.clone())
                    .title("Skyjet Overlay").decorations(false).transparent(true).shadow(false).always_on_top(true).skip_taskbar(true)
                    .focused(false).focusable(false).resizable(false).visible(false)
                    // Keeps Skyjet's own marks out of the screenshots Claude sees.
                    .content_protected(true).build()?;
                w.set_ignore_cursor_events(true)?;
                w
            }
        };
        w.set_position(*m.position())?;
        w.set_size(*m.size())?;
        if show { w.show()?; }
    }
    Ok(())
}

pub fn own_rects(app: &AppHandle) -> Vec<Rect> {
    let shown = bar(app).filter(|b| b.is_visible().unwrap_or(true)).and_then(|b| b.hwnd().ok()).map(|h| HWND(h.0))
        // Windows sends the mouse past it only once this style is really set.
        .filter(|h| !(passing(app) && unsafe { GetWindowLongPtrW(*h, GWL_EXSTYLE) } & WS_EX_TRANSPARENT.0 as isize != 0))
        .map(|h| drawn(app, h)).unwrap_or_default();
    // One behind everything is in nobody's way. On the bare desktop the input layer still refuses to press it.
    pages(app).filter(|w| w.is_visible().unwrap_or(true) && !w.hwnd().is_ok_and(|h| hindmost(HWND(h.0)))).filter_map(|w| {
        let (p, s) = (w.outer_position().ok()?, w.outer_size().ok()?);
        Some(Rect { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 })
    }).chain(shown).collect()
}

pub fn own_focused(app: &AppHandle) -> bool {
    app.webview_windows().values().any(|w| w.is_focused().unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_takes_the_mouse_again_once_the_user_reached_for_it() {
        let mut aside = Some(Instant::now());
        assert!(lets_through(&mut aside, false, true));
        assert!(!lets_through(&mut aside, true, true), "the user moved the mouse");
        assert!(!lets_through(&mut aside, false, true), "a still hand on the orb is about to press it");
        aside = Instant::now().checked_sub(QUICK);
        assert!(lets_through(&mut aside, false, true) && !lets_through(&mut aside, false, false));
    }
    #[test]
    fn the_orb_rests_anywhere_but_whole() {
        let areas = [Rect { x: 0, y: 0, w: 1920, h: 1040 }, Rect { x: -2560, y: -300, w: 2560, h: 1400 }];
        let at = |p| rest(p, 31, &areas).unwrap();
        assert_eq!(at((700, 900)), ((700, 900), areas[0]));
        // Corners, the taskbar, and a monitor to the left of and above the first.
        assert_eq!(at((1919, 1079)).0, (1889, 1009));
        assert_eq!(at((-2600, -400)), ((-2529, -269), areas[1]));
        assert_eq!(at((-20, 500)), ((-31, 500), areas[1]));
        assert_eq!(at((10, 500)).0, (31, 500));
        assert_eq!(room((31, 500), areas[0]), Room { left: 31, right: 1889, top: 500, bottom: 540 });
        assert!(rest((0, 0), 31, &[]).is_none());
    }
}
