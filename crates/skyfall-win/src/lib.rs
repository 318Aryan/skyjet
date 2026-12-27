//! The computer: Skyfall's Windows implementation of `Desktop`.
mod apps;
mod audio;
mod files;
pub mod hotkeys;
mod input;
#[cfg(test)]
mod live;
mod shot;
mod uia;
pub mod watch;
mod win;

use anyhow::{Result, anyhow, ensure};
use skyfall_core::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError, mpsc::{RecvTimeoutError, channel}},
    time::{Duration, Instant},
};
use windows::Win32::{
    System::Com::{COINIT_APARTMENTTHREADED, CoIncrementMTAUsage, CoInitializeEx, CoUninitialize},
    UI::{
        HiDpi::{AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetThreadDpiAwarenessContext, SetProcessDpiAwarenessContext},
        Input::KeyboardAndMouse::VK_DELETE,
        Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, AssocQueryStringW},
    },
};
use windows::core::{PWSTR, w};

/// Polls until `ok` or the time is up.
pub(crate) fn poll(limit: Duration, ok: impl Fn() -> bool) -> bool {
    let end = Instant::now() + limit;
    loop {
        if ok() { return true; }
        if Instant::now() >= end { return false; }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Runs a call that may hang on its own thread, which is left behind if it does.
pub(crate) fn timed<T: Send + 'static>(limit: Duration, late: &str, f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    let (tx, rx) = channel();
    std::thread::spawn(move || { let _ = tx.send(f()); });
    rx.recv_timeout(limit).unwrap_or_else(|e| Err(match e {
        RecvTimeoutError::Timeout => anyhow!("{late}"),
        RecvTimeoutError::Disconnected => anyhow!("an internal error stopped the action"),
    }))
}

pub(crate) struct Sta;
impl Drop for Sta { fn drop(&mut self) { unsafe { CoUninitialize() }; } }
/// Shell objects need a single-threaded apartment. Keep the guard alive longer than the objects.
pub(crate) fn sta() -> Result<Sta> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
    Ok(Sta)
}

/// Makes coordinates physical pixels on every monitor. Call before creating any window.
pub fn set_dpi_aware() {
    // Fails when a manifest or Tauri already did it; `WinDesktop::new` checks the result.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

pub struct WinDesktop {
    apps: Arc<apps::Registry>,
    uia: uia::Uia,
    /// One input sequence at a time. `release_inputs` does not take it.
    input: Mutex<()>,
    person: watch::UserInput,
}

impl WinDesktop {
    pub fn new() -> Result<Arc<Self>> {
        set_dpi_aware();
        ensure!(unsafe { AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.as_bool(), "this process is not per-monitor DPI aware");
        // Lets any worker thread use COM and WinRT without initializing it first.
        unsafe { CoIncrementMTAUsage() }?;
        watch::start_history()?;
        let apps = Arc::<apps::Registry>::default();
        apps.refresh();
        Ok(Arc::new(Self { apps, uia: uia::Uia::new(), input: Mutex::new(()), person: watch::UserInput::watch()? }))
    }

    /// Time since the person last touched the mouse or keyboard; None if not since start-up.
    pub fn since_user_input(&self) -> Option<Duration> { self.person.last().map(|t| t.elapsed()) }

    /// `f` runs after the first listing of installed apps (at once if that is done) and whenever the list changes.
    pub fn on_apps_changed(&self, f: impl Fn() + Send + Sync + 'static) { self.apps.on_changed(Arc::new(f)); }

    /// Runs `open`, then waits for a matching window to appear, change its title or come to the front.
    fn open_and_watch(&self, limit: Duration, permit: &Permit, open: impl FnOnce() -> Result<()>, mine: impl Fn(&WindowInfo) -> bool) -> Result<bool> {
        let before: HashMap<i64, (String, bool)> = win::list().into_iter().map(|w| (w.hwnd, (w.title, w.foreground))).collect();
        open()?;
        let start = Instant::now();
        while start.elapsed() < limit {
            permit.check()?;
            let now = win::list().into_iter().find(|w| {
                before.get(&w.hwnd).is_none_or(|(t, fg)| *t != w.title || (w.foreground && !fg)) && mine(w)
            });
            if let Some(w) = now { return Ok(w.foreground || poll(Duration::from_millis(400), || win::foreground() == win::hwnd(w.hwnd)) || win::focus(win::hwnd(w.hwnd), permit)?); }
            // It was in front already and simply stayed there.
            if start.elapsed() > Duration::from_millis(1500) && win::list().iter().any(|w| w.foreground && mine(w)) { return Ok(true); }
            std::thread::sleep(Duration::from_millis(30));
        }
        Ok(false)
    }

    fn type_text(&self, text: &str, permit: &Permit) -> Result<bool> {
        let count = |t: Option<String>| t.map(|t| uia::plain(&t).matches(&uia::plain(text)).count());
        let before = count(self.uia.focused_text());
        input::type_text(text, permit)?;
        let Some(before) = before.filter(|_| !text.is_empty()) else { return Ok(false) };
        let end = Instant::now() + Duration::from_millis(800);
        while Instant::now() < end {
            if count(self.uia.focused_text()).is_some_and(|n| n > before) { return Ok(true); }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(false)
    }

    fn previous_window(&self, permit: &Permit) -> Result<(bool, String)> {
        let open = win::list();
        let next = pick_previous(&watch::foreground_history(), &open).ok_or_else(|| anyhow!("there is no other window to go back to"))?;
        Ok((win::focus(win::hwnd(next.hwnd), permit)?, format!("Switched to {}", next.title)))
    }

    fn element(&self, hwnd: i64, acted: uia::Acted, permit: &Permit, by_hand: impl FnOnce((i32, i32)) -> Result<bool>) -> Result<(bool, String)> {
        match acted {
            uia::Acted::Done { verified, detail } => Ok((verified, detail)),
            uia::Acted::ByHand { at, name } => {
                ensure!(win::focus(win::hwnd(hwnd), permit)?, "could not bring the window of \"{name}\" to the front");
                Ok((by_hand(at)?, format!("Used \"{name}\"")))
            }
        }
    }
}

/// The window used before the current one. Skyfall's own windows are in neither list, so with
/// Skyfall in front the "current" window is the one the user came from.
fn pick_previous<'a>(history: &[i64], open: &'a [WindowInfo]) -> Option<&'a WindowInfo> {
    let find = |h: &i64| open.iter().find(|w| w.hwnd == *h);
    let mut recent = history.iter().filter_map(find);
    let current = open.iter().find(|w| w.foreground).or_else(|| recent.next()).or(open.first())?.hwnd;
    history.iter().filter_map(find).chain(open.iter().filter(|w| !w.minimized)).find(|w| w.hwnd != current)
}

fn valid_url(u: &str) -> Result<&str> {
    let u = u.trim();
    let l = u.to_ascii_lowercase();
    let host = l.strip_prefix("https://").or_else(|| l.strip_prefix("http://"));
    ensure!(host.is_some_and(|h| !h.is_empty()) && !u.contains(|c: char| c.is_control() || c.is_whitespace() || c == '"'), "only complete http and https links can be opened");
    Ok(u)
}

fn browser() -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    unsafe { AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, w!("https"), w!("open"), Some(PWSTR(buf.as_mut_ptr())), &mut n) }.ok().ok()?;
    let path = String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)]);
    Some(std::path::Path::new(&path).file_stem()?.to_string_lossy().to_lowercase())
}

impl Desktop for WinDesktop {
    fn context(&self) -> DesktopContext { DesktopContext { windows: win::list() } }
    fn apps(&self) -> Arc<Vec<AppEntry>> { self.apps.list() }

    fn execute(&self, action: &Action, permit: &Permit) -> Result<Outcome> {
        permit.check()?;
        let mut data = serde_json::Value::Null;
        let one_at_a_time = || self.input.lock().unwrap_or_else(PoisonError::into_inner);
        let (verified, detail) = match action {
            Action::OpenUrl { url } => {
                let (url, browser) = (valid_url(url)?, browser());
                let ok = self.open_and_watch(Duration::from_secs(3), permit, || apps::shell_open(url, permit), |w| Some(&w.app) == browser.as_ref())?;
                (ok, format!("Opened {url}"))
            }
            Action::LaunchApp { app_id, .. } => {
                let apps = self.apps();
                let app = apps.iter().find(|a| a.id == *app_id).ok_or_else(|| anyhow!("that app is not installed"))?;
                let target = format!("shell:AppsFolder\\{}", app.id);
                let ok = self.open_and_watch(Duration::from_secs(5), permit, || apps::shell_open(&target, permit), |w| apps::is_window_of(app, w))?;
                (ok, format!("Opened {}", app.name))
            }
            Action::OpenPath { path } => {
                let p = files::clean(path)?;
                ensure!(p.exists(), "{} does not exist", p.display());
                let name = p.file_stem().unwrap_or(p.as_os_str()).to_string_lossy().to_lowercase();
                let ok = self.open_and_watch(Duration::from_secs(4), permit, || apps::shell_open(&p.to_string_lossy(), permit), |w| w.title.to_lowercase().contains(&name))?;
                (ok, format!("Opened {}", p.display()))
            }
            Action::SearchFiles { query } => {
                let detail;
                (detail, data) = files::search(query, permit)?;
                (true, detail)
            }
            Action::FocusWindow { hwnd, title } => (win::focus(win::hwnd(*hwnd), permit)?, format!("Switched to {title}")),
            Action::PreviousWindow => self.previous_window(permit)?,
            Action::Window { op, hwnd } => win::operate(*op, *hwnd, permit)?,
            Action::Volume { op } => audio::volume(*op, permit)?,
            Action::Media { op } => {
                let (op, permit) = (*op, permit.clone());
                timed(Duration::from_secs(5), "the media player did not answer", move || audio::media(op, &permit))?
            }
            Action::Hotkey { keys } => {
                let _one = one_at_a_time();
                input::hotkey(keys, permit)?;
                (false, format!("Pressed {}", keys.join("+")))
            }
            Action::TypeText { text } => {
                let _one = one_at_a_time();
                (self.type_text(text, permit)?, format!("Typed {} characters", text.chars().count()))
            }
            Action::InvokeElement { hwnd, element } => {
                let _one = one_at_a_time();
                win::ensure_user_window(win::hwnd(*hwnd))?;
                win::ensure_controllable(win::hwnd(*hwnd))?;
                let acted = self.uia.invoke(*hwnd, *element, permit)?;
                self.element(*hwnd, acted, permit, |(x, y)| {
                    ensure!(input::window_at(x, y) == win::hwnd(*hwnd), "something covers that element");
                    input::click(x, y, MouseButton::Left, 1, permit)?;
                    Ok(false)
                })?
            }
            Action::SetElementText { hwnd, element, text } => {
                let _one = one_at_a_time();
                win::ensure_user_window(win::hwnd(*hwnd))?;
                win::ensure_controllable(win::hwnd(*hwnd))?;
                let acted = self.uia.set_text(*hwnd, *element, text.clone(), permit)?;
                self.element(*hwnd, acted, permit, |_| {
                    ensure!(self.uia.is_focused(*hwnd, *element), "that field did not accept the keyboard focus");
                    input::hotkey(&["ctrl".into(), "a".into()], permit)?;
                    if text.is_empty() { input::press(VK_DELETE, permit)?; } else { input::type_text(text, permit)?; }
                    let uia = &self.uia;
                    Ok(poll(Duration::from_millis(500), || uia.focused_text().is_some_and(|t| uia::same_text(&t, text))))
                })?
            }
            Action::Click { x, y, button, count } => {
                let _one = one_at_a_time();
                input::click(*x, *y, *button, *count, permit)?;
                (false, format!("Clicked at ({x}, {y})"))
            }
            Action::MoveCursor { x, y } => {
                let _one = one_at_a_time();
                (input::move_to(*x, *y, permit)?, format!("Moved the pointer to ({x}, {y})"))
            }
            Action::Scroll { x, y, dx, dy } => {
                let _one = one_at_a_time();
                input::scroll(*x, *y, *dx, *dy, permit)?;
                (false, "Scrolled".into())
            }
            Action::Drag { from, to } => {
                let _one = one_at_a_time();
                input::drag(*from, *to, permit)?;
                (false, "Dragged".into())
            }
            Action::CreateFolder { path } => files::create_folder(path, permit)?,
            Action::MovePath { from, to } => files::transfer(from, to, false, permit)?,
            Action::CopyPath { from, to } => files::transfer(from, to, true, permit)?,
            Action::DeletePath { path, permanent } => files::delete(path, *permanent, permit)?,
        };
        Ok(Outcome { verified, detail, data })
    }

    fn inspect(&self, hwnd: i64) -> Result<Vec<UiElement>> {
        win::ensure_user_window(win::hwnd(hwnd))?;
        self.uia.inspect(hwnd)
    }
    fn element_at(&self, x: i32, y: i32) -> Result<Option<UiElement>> { self.uia.at(x, y) }
    fn focused_element(&self) -> Result<Option<UiElement>> { self.uia.focused() }
    fn selected_text(&self) -> Result<Option<String>> { self.uia.selected_text() }
    fn monitors(&self) -> Vec<Monitor> { shot::monitors() }
    fn screenshot(&self, target: ShotTarget, max_edge: u32, excluded: &[String]) -> Result<Screenshot> { shot::take(target, max_edge, excluded) }
    fn release_inputs(&self) { input::release_all(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(hwnd: i64, foreground: bool) -> WindowInfo { WindowInfo { hwnd, foreground, ..Default::default() } }

    #[test]
    fn previous_window_skips_current_and_closed_ones() {
        let open = [w(1, true), w(2, false), w(3, false)];
        assert_eq!(pick_previous(&[1, 9, 3, 2], &open).unwrap().hwnd, 3);
        assert_eq!(pick_previous(&[], &open).unwrap().hwnd, 2);
        // Skyfall in front: 1 is where the user came from, so 3 is the previous one.
        assert_eq!(pick_previous(&[1, 3], &[w(1, false), w(2, false), w(3, false)]).unwrap().hwnd, 3);
        assert!(pick_previous(&[1], &[w(1, true)]).is_none());
    }

    #[test]
    fn only_plain_web_links() {
        assert!(valid_url(" HTTPS://example.com/a?b=c ").is_ok());
        for bad in ["file:///c:/x", "https://", "https://a.com/ --flag", "javascript:1", "https://a\"b", "example.com"] { assert!(valid_url(bad).is_err(), "{bad}"); }
    }
}
