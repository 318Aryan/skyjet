//! The computer: Skyjet's macOS implementation of `Desktop`. It has the same surface as `skyfall-win`, and the app uses it under that name.
//! Whatever is missing says so with `NOT_YET`; nothing here pretends to have worked.
#![cfg(target_os = "macos")]
mod apps;
mod ax;
mod files;
#[path = "../../skyfall-win/src/find.rs"]
mod find;
pub mod hotkeys;
mod input;
mod keys;
mod media;
#[path = "../../skyfall-win/src/office.rs"]
mod office;
#[path = "../../skyfall-win/src/scene.rs"]
mod scene;
mod shot;
mod tabs;
mod tap;
mod uia;
pub mod watch;
#[path = "../../skyfall-win/src/web.rs"]
pub mod web;
mod web_os;
mod win;
pub mod window;

use anyhow::{Result, anyhow, bail, ensure};
use objc2_core_graphics::{CGDirectDisplayID, CGDisplayBounds, CGDisplayCopyDisplayMode, CGDisplayMode, CGEvent, CGEventSource, CGEventSourceStateID, CGGetActiveDisplayList, CGMainDisplayID, CGMouseButton};
use objc2_foundation::MainThreadMarker;
use skyfall_core::*;
use std::{sync::{Arc, Mutex, RwLock, mpsc::channel}, time::{Duration, Instant}};

pub(crate) const NOT_YET: &str = "not available on Mac yet";

/// Asks until `ok` or the time is up.
pub(crate) fn poll(limit: Duration, ok: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if ok() { return true; }
        if start.elapsed() >= limit { return false; }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// AppKit answers only on the main thread, which Tauri keeps running.
pub(crate) fn on_main<T: Send + 'static>(f: impl FnOnce(MainThreadMarker) -> T + Send + 'static) -> Result<T> {
    if let Some(m) = MainThreadMarker::new() { return Ok(f(m)); }
    let (tx, rx) = channel();
    dispatch2::DispatchQueue::main().exec_async(move || if let Some(m) = MainThreadMarker::new() { let _ = tx.send(f(m)); });
    rx.recv_timeout(Duration::from_secs(1)).map_err(|_| anyhow!("macOS did not answer in time"))
}

/// Pixels per point of a screen.
fn scale_of(d: CGDirectDisplayID) -> f64 {
    let m = CGDisplayCopyDisplayMode(d);
    let (wide, points) = (CGDisplayMode::pixel_width(m.as_deref()), CGDisplayMode::width(m.as_deref()));
    if wide == 0 || points == 0 { 1.0 } else { wide as f64 / points as f64 }
}
/// macOS counts in points, whose size in pixels differs from screen to screen. Skyjet counts in pixels of the main screen everywhere,
/// so that there is one desktop without gaps or overlaps.
pub(crate) fn scale() -> f64 { scale_of(CGMainDisplayID()) }
/// From points, counted from the top left corner of the main screen.
pub fn pixels(x: f64, y: f64, w: f64, h: f64) -> Rect { scaled(scale(), x, y, w, h) }
fn scaled(s: f64, x: f64, y: f64, w: f64, h: f64) -> Rect { let n = |v: f64| (v * s).round() as i32; Rect { x: n(x), y: n(y), w: n(w), h: n(h) } }
pub fn points(r: Rect) -> (f64, f64, f64, f64) { let s = scale(); (f64::from(r.x) / s, f64::from(r.y) / s, f64::from(r.w) / s, f64::from(r.h) / s) }

pub fn cursor() -> Option<(i32, i32)> {
    let p = CGEvent::location(Some(&*CGEvent::new(None)?));
    let r = pixels(p.x, p.y, 0.0, 0.0);
    Some((r.x, r.y))
}
/// Whether the main mouse button is down.
pub fn button_down() -> bool { CGEventSource::button_state(CGEventSourceStateID::CombinedSessionState, CGMouseButton::Left) }

/// What macOS does not let Skyjet do yet, in words for the user. macOS shows its own question for each the first time.
pub fn missing_permissions() -> Vec<String> {
    use objc2_core_foundation::{CFBoolean, CFDictionary, CFType};
    let ask = CFDictionary::<objc2_core_foundation::CFString, CFType>::from_slices(&[unsafe { objc2_application_services::kAXTrustedCheckOptionPrompt }], &[CFBoolean::new(true).as_ref()]);
    let hands = unsafe { objc2_application_services::AXIsProcessTrustedWithOptions(Some(ask.as_ref())) };
    let eyes = objc2_core_graphics::CGPreflightScreenCaptureAccess() || objc2_core_graphics::CGRequestScreenCaptureAccess();
    let mut out = vec![];
    if !hands { out.push("Skyjet cannot use other apps yet. Open System Settings, Privacy & Security, Accessibility and switch on Skyjet. Until then it only talks.".into()); }
    if !eyes { out.push("Skyjet cannot see the screen yet. Open System Settings, Privacy & Security, Screen & System Audio Recording, switch on Skyjet, and start it again.".into()); }
    out
}

/// Only Windows needs it.
pub fn set_dpi_aware() {}

/// The two letters of the user's country, such as "IN".
pub fn country() -> String { objc2_foundation::NSLocale::currentLocale().regionCode().map(|c| c.to_string()).unwrap_or_default() }

pub fn folders() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    ["Desktop", "Documents", "Downloads", "Pictures"].map(|f| format!("{home}/{f}")).join(", ")
}

/// The screen as it is, for the overlay to enlarge for a moment.
pub fn view(_: Rect, _: Vec<String>) -> Result<Vec<u8>> { bail!("looking closer is {NOT_YET}") }

pub(crate) fn screens() -> Vec<Monitor> {
    let (mut ids, mut n) = ([0; 16], 0);
    let _ = unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n) };
    ids[..n as usize].iter().enumerate().map(|(i, &d)| {
        let b = CGDisplayBounds(d);
        Monitor { index: i as u32, rect: pixels(b.origin.x, b.origin.y, b.size.width, b.size.height), scale: scale_of(d) as f32, primary: d == CGMainDisplayID() }
    }).collect()
}

type Told = Box<dyn Fn() + Send + Sync>;

/// The name the app knows it by.
pub struct WinDesktop {
    person: watch::UserInput,
    book: ax::Book,
    scene: scene::Scene,
    apps: RwLock<Arc<Vec<AppEntry>>>,
    told: Mutex<Option<Told>>,
    /// One input sequence at a time. `release_inputs` does not take it.
    input: Mutex<()>,
    /// The windows that were in front, newest last.
    history: Mutex<Vec<i64>>,
}

impl WinDesktop {
    pub fn new() -> Result<Arc<Self>> {
        web::web();
        let book = ax::Book::default();
        let d = Arc::new(Self { person: watch::UserInput::watch()?, scene: scene::Scene::new(book.clone()), book, apps: RwLock::new(Arc::new(apps::installed())), told: Mutex::default(), input: Mutex::default(), history: Mutex::default() });
        let weak = Arc::downgrade(&d);
        std::thread::Builder::new().name("skyfall-apps".into()).spawn(move || for n in 1u64.. {
            std::thread::sleep(Duration::from_millis(500));
            let Some(d) = weak.upgrade() else { return };
            if let Some(w) = win::foreground() { let mut h = lock(&d.history); if h.last() != Some(&w) { h.retain(|x| *x != w); h.push(w); if h.len() > 64 { h.remove(0); } } }
            if !n.is_multiple_of(60) { continue; }
            let now = apps::installed();
            if **d.apps.read().unwrap_or_else(|e| e.into_inner()) == now { continue; }
            *d.apps.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(now);
            if let Some(f) = &*lock(&d.told) { f(); }
        })?;
        Ok(d)
    }
    /// As in `skyfall-win`: called within milliseconds and then at most every 100 ms, on the watching thread.
    pub fn on_user_input(&self, f: impl Fn(watch::Touch) + Send + Sync + 'static) { self.person.listen(f); }
    pub fn set_own_shortcuts(&self, shortcuts: &[&str]) { self.person.set_own(shortcuts.iter().filter_map(|s| keys::parse_shortcut(s).ok()).collect()); }
    pub fn since_user_input(&self) -> Option<Duration> { self.person.last().map(|t| t.elapsed()) }
    /// `f` runs at once and whenever the list of apps changes.
    pub fn on_apps_changed(&self, f: impl Fn() + Send + Sync + 'static) { f(); *lock(&self.told) = Some(Box::new(f)); }

    fn previous(&self, permit: &Permit) -> Result<(bool, String)> {
        let open = win::list();
        let now = open.iter().find(|w| w.foreground).or(open.first()).map(|w| w.hwnd);
        let history = lock(&self.history).clone();
        let next = history.iter().rev().filter_map(|h| open.iter().find(|w| w.hwnd == *h)).chain(open.iter().filter(|w| !w.minimized)).find(|w| Some(w.hwnd) != now).ok_or_else(|| anyhow!("there is no other window to go back to"))?;
        Ok((win::focus(next.hwnd, permit)?, format!("Switched to {}", next.title)))
    }
    fn type_text(&self, text: &str, permit: &Permit) -> Result<bool> {
        // The window that was judged. Reading its text may take long enough for another one to come up.
        let target = win::foreground().ok_or_else(|| anyhow!("no window has the keyboard focus"))?;
        let count = |t: Option<String>| t.map(|t| t.matches(text).count());
        let before = count(ax::focused_text());
        input::type_text(target, text, permit)?;
        Ok(!text.is_empty() && poll(Duration::from_millis(800), || count(ax::focused_text()).is_some_and(|n| n > before.unwrap_or(0))))
    }
    fn fill(&self, hwnd: i64, id: u32, text: &str, permit: &Permit) -> Result<(bool, String)> {
        let window = win::open(hwnd)?;
        let (done, name) = self.book.fill(hwnd, id, win::editor(&win::app_of(window.pid())), text, permit)?;
        let detail = format!("Set \"{name}\"");
        if done { return Ok((true, detail)); }
        // Typed line breaks press Return, which may send, and nobody was asked about that.
        ensure!(!text.contains(['\n', '\r', '\t']), "this field only takes typed text, where a line break may send it; click it and use type_text, which asks the user first");
        ensure!(win::focus(hwnd, permit)?, "could not bring the window of \"{name}\" to the front");
        input::hotkey(&["ctrl".into(), "a".into()], permit)?;
        if text.is_empty() { input::hotkey(&["backspace".into()], permit)?; } else { input::type_text(hwnd, text, permit)?; }
        Ok((poll(Duration::from_millis(500), || self.book.holds(hwnd, id, text)), detail))
    }
}

impl Desktop for WinDesktop {
    fn context(&self) -> DesktopContext { DesktopContext { windows: win::list() } }
    fn apps(&self) -> Arc<Vec<AppEntry>> { self.apps.read().unwrap_or_else(|e| e.into_inner()).clone() }

    fn execute(&self, action: &Action, permit: &Permit) -> Result<Outcome> {
        permit.check()?;
        let _touch = self.scene.touch();
        let mut data = serde_json::Value::Null;
        let one_at_a_time = || lock(&self.input);
        let (verified, detail) = match action {
            Action::OpenUrl { url } => { let (ok, detail); (ok, detail, data) = self.open_url(url, permit)?; (ok, detail) }
            Action::LaunchApp { app_id, .. } => {
                let apps = self.apps();
                apps::launch(apps.iter().find(|a| a.id == *app_id).ok_or_else(|| anyhow!("that app is not installed"))?, permit)?
            }
            Action::FocusWindow { hwnd, title } => { let ok; (ok, data) = self.focus(*hwnd, title, permit)?; (ok, format!("Switched to {title}")) }
            Action::PreviousWindow => self.previous(permit)?,
            Action::Window { op, hwnd } => win::operate(*op, *hwnd, permit)?,
            Action::Volume { op } => apps::volume(*op, permit)?,
            Action::Hotkey { keys } => { let _one = one_at_a_time(); input::hotkey(keys, permit)?; (false, format!("Pressed {}", keys.join("+"))) }
            Action::TypeText { text } => { let _one = one_at_a_time(); (self.type_text(text, permit)?, format!("Typed {} characters", text.chars().count())) }
            Action::InvokeElement { hwnd, element } => {
                let _one = one_at_a_time();
                let window = win::open(*hwnd)?;
                if let Some((e, name)) = self.book.on_page(*hwnd, *element) { self.press_on_page(*hwnd, &e, &name, permit)? } else { match self.book.press(*hwnd, *element, win::editor(&win::app_of(window.pid())), permit)? {
                    Ok(done) => done,
                    Err(at) => {
                        ensure!(win::focus(*hwnd, permit)?, "could not bring that window to the front");
                        let (x, y) = at.center();
                        ensure!(win::at(x, y)?.id == *hwnd, "something covers that element");
                        input::click(x, y, MouseButton::Left, 1, permit)?;
                        (false, format!("Clicked at ({x}, {y})"))
                    }
                } }
            }
            Action::SetElementText { hwnd, element, text } => { let _one = one_at_a_time(); match self.book.on_page(*hwnd, *element) { Some((e, name)) => self.fill_on_page(*hwnd, &e, &name, text, permit)?, None => self.fill(*hwnd, *element, text, permit)? } }
            Action::Click { x, y, button, count } => { let _one = one_at_a_time(); input::click(*x, *y, *button, *count, permit)?; (false, format!("Clicked at ({x}, {y})")) }
            Action::MoveCursor { x, y } => { let _one = one_at_a_time(); (input::move_to(*x, *y, permit)?, format!("Moved the pointer to ({x}, {y})")) }
            Action::Scroll { x, y, dx, dy } => { let _one = one_at_a_time(); input::scroll(*x, *y, *dx, *dy, permit)?; (false, "Scrolled".into()) }
            Action::Drag { from, to } => { let _one = one_at_a_time(); input::drag(*from, *to, permit)?; (false, "Dragged".into()) }
            Action::OpenPath { path } => apps::open_path(path, permit)?,
            Action::SearchFiles { query } => { let detail; (detail, data) = files::search(query, permit)?; (true, detail) }
            Action::CreateFolder { path } => files::create_folder(path, permit)?,
            Action::CreateFile { path, text } => files::create_file(path, text, permit)?,
            Action::MovePath { from, to } => files::transfer(from, to, false, permit)?,
            Action::CopyPath { from, to } => files::transfer(from, to, true, permit)?,
            Action::DeletePath { path, permanent } => files::delete(path, *permanent, permit)?,
            Action::Brightness { .. } => bail!("macOS gives apps no supported way to change the brightness; use the keys on the keyboard or Control Center"),
            Action::Media { op } => { let _one = one_at_a_time(); media::media(*op, permit)? }
            Action::Record { .. } => bail!("recording the screen is {NOT_YET}"),
        };
        Ok(Outcome { verified, detail, data })
    }

    fn inspect(&self, hwnd: i64) -> Result<Vec<UiElement>> {
        win::open(hwnd)?;
        self.scene.person_touched(self.person.last());
        if let Some(known) = self.scene.inspect(hwnd) { return Ok(known); }
        Ok(self.book.tell(hwnd, &uia::read(&self.book, hwnd)?))
    }
    fn element_at(&self, x: i32, y: i32) -> Result<Option<UiElement>> {
        ax::allowed()?;
        let d = win::at(x, y)?;
        // The menu bar is drawn by the system for the app in front.
        let pid = if d.layer == 0 { d.pid } else { ax::Ax::front_app().map_or(d.pid, |a| a.pid()) };
        let (px, py, ..) = points(Rect { x, y, w: 0, h: 0 });
        Ok(ax::at(pid, px, py).and_then(|e| ax::one(&e, win::editor(&win::app_of(pid)))))
    }
    fn focused_element(&self) -> Result<Option<UiElement>> { ax::allowed()?; Ok(ax::focused().and_then(|e| ax::one(&e, win::editor(&win::app_of(e.pid()))))) }
    fn selected_text(&self) -> Result<Option<String>> { ax::allowed()?; Ok(ax::selected_text()) }
    fn monitors(&self) -> Vec<Monitor> { screens() }
    fn screenshot(&self, target: ShotTarget, max_edge: u32, excluded: &[String]) -> Result<Screenshot> { shot::take(target, max_edge, excluded) }
    fn record(&self, _: ShotTarget, _: Option<Rect>, _: u32, _: &[String], _: &Permit) -> Result<Outcome> { bail!("recording the screen is {NOT_YET}") }
    fn photo(&self, _: u32, _: &Permit) -> Result<Screenshot> { bail!("the camera is {NOT_YET}") }
    fn open_here(&self, url: &str, permit: &Permit) -> Result<Option<Outcome>> { let _touch = self.scene.touch(); self.go_on_here(url, permit) }
    fn tabs(&self) -> Vec<OpenTab> { self.open_tabs() }
    fn page_text(&self, hwnd: i64) -> Result<String> { let t = self.whole(hwnd)?.text(false); ensure!(!t.trim().is_empty(), "its text cannot be read"); Ok(t) }
    fn linked_text(&self, hwnd: i64) -> Option<String> { Some(self.whole(hwnd).ok()?.text(true)) }
    fn links(&self, hwnd: i64) -> Result<Vec<(String, String)>> { Ok(self.whole(hwnd)?.links()) }
    fn loaded(&self, hwnd: i64) -> Option<u32> { self.scene.loaded(hwnd) }
    fn changes(&self, since: u64, private: &[String], wait: Duration) -> Result<Changes> { ax::allowed()?; self.scene.person_touched(self.person.last()); Ok(self.scene.changes(since, private, wait)) }
    fn release_inputs(&self) { input::release_all() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn points_become_pixels_and_come_back() {
        assert_eq!(scaled(2.0, -10.0, 5.5, 100.0, 50.0), Rect { x: -20, y: 11, w: 200, h: 100 });
        let (x, y, w, h) = points(pixels(-10.0, 5.0, 100.0, 50.0));
        assert_eq!((x, y, w, h), (-10.0, 5.0, 100.0, 50.0));
    }
    #[test]
    fn there_is_one_main_screen_at_the_origin() {
        let d = WinDesktop::new().unwrap();
        let m = d.monitors();
        assert_eq!(m.iter().filter(|m| m.primary && (m.rect.x, m.rect.y) == (0, 0) && m.rect.w > 0).count(), 1, "{m:?}");
        assert!(cursor().is_some());
    }
}
