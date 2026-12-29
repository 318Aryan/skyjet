//! The computer: Skyfall's Windows implementation of `Desktop`.
mod apps;
mod audio;
mod camera;
mod files;
pub mod hotkeys;
mod input;
#[cfg(test)]
mod live;
mod record;
mod scene;
mod shot;
mod startmenu;
mod uia;
pub mod watch;
mod win;

use anyhow::{Result, anyhow, bail, ensure};
use skyfall_core::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError, mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel}},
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

/// Polls until `ok` or the time is up. The checks are cheap reads of window state, so asking every
/// millisecond at first notices an effect sooner than Windows would deliver an event about it.
pub(crate) fn poll(limit: Duration, ok: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if ok() { return true; }
        let waited = start.elapsed();
        if waited >= limit { return false; }
        std::thread::sleep(Duration::from_millis(if waited < Duration::from_millis(100) { 1 } else { 5 }));
    }
}

/// Runs a call that may hang on its own thread, which is left behind if it does.
pub(crate) fn start<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Receiver<Result<T>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || { let _ = tx.send(f()); });
    rx
}

pub(crate) fn timed<T: Send + 'static>(limit: Duration, late: &str, f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    start(f).recv_timeout(limit).unwrap_or_else(|e| Err(match e {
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

pub use shot::view;

pub struct WinDesktop {
    apps: Arc<apps::Registry>,
    uia: uia::Uia,
    scene: scene::Scene,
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
        let book = uia::Book::default();
        Ok(Arc::new(Self { apps, scene: scene::Scene::new(book.clone()), uia: uia::Uia::new(book), input: Mutex::new(()), person: watch::UserInput::watch()? }))
    }

    /// Calls `f` when the person steers the mouse, clicks, scrolls or presses a key, within milliseconds and then at most
    /// every 100 ms while it goes on. Skyfall's own input and shortcuts and a knocked mouse do not count.
    /// `f` runs on the watching thread, so it must not block. Only the first `f` is kept.
    pub fn on_user_input(&self, f: impl Fn(watch::Touch) + Send + Sync + 'static) { self.person.listen(f); }

    /// The talk, stop and open shortcuts, which are not a takeover. Replaces the earlier list; unreadable ones are skipped.
    pub fn set_own_shortcuts(&self, shortcuts: &[&str]) {
        self.person.set_own(shortcuts.iter().filter_map(|s| input::parse_shortcut(s).ok()).map(|(m, k)| (m.0, k)).collect());
    }

    /// Time since the person last touched the mouse or keyboard; None if not since start-up.
    pub fn since_user_input(&self) -> Option<Duration> { self.person.last().map(|t| t.elapsed()) }

    /// `f` runs after the first listing of installed apps (at once if that is done) and whenever the list changes.
    pub fn on_apps_changed(&self, f: impl Fn() + Send + Sync + 'static) { self.apps.on_changed(Arc::new(f)); }

    /// Waits until `seen` returns something, for `limit` after the reply that it is open.
    fn open<T>(&self, reply: Receiver<Result<()>>, limit: Duration, permit: &Permit, seen: impl Fn(Option<Duration>) -> Option<T>) -> Result<Option<T>> {
        let (start, mut opened) = (Instant::now(), None::<Instant>);
        loop {
            permit.check()?;
            if opened.is_none() {
                match reply.try_recv() {
                    Ok(r) => { r?; opened = Some(Instant::now()); }
                    Err(TryRecvError::Disconnected) => bail!("an internal error stopped the action"),
                    Err(TryRecvError::Empty) => ensure!(start.elapsed() < Duration::from_secs(15), "Windows did not finish opening it (it may be waiting for an administrator prompt)"),
                }
            }
            if let Some(t) = seen(opened.map(|t| t.elapsed())) { return Ok(Some(t)); }
            if opened.is_some_and(|t| t.elapsed() > limit) { return Ok(None); }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn to_front(h: i64, permit: &Permit) -> Result<bool> {
        Ok(poll(Duration::from_millis(400), || permit.cancelled() || win::foreground() == win::hwnd(h)) || win::focus(win::hwnd(h), permit)?)
    }

    /// Opens something and waits for a matching window to appear, change its title or come to the front.
    fn open_and_watch(&self, target: &str, limit: Duration, permit: &Permit, mine: impl Fn(&WindowInfo) -> bool) -> Result<bool> {
        let before = windows_now();
        self.watch(&before, apps::shell_open(target, permit), limit, permit, mine)
    }

    fn watch(&self, before: &Before, reply: Receiver<Result<()>>, limit: Duration, permit: &Permit, mine: impl Fn(&WindowInfo) -> bool) -> Result<bool> {
        let found = self.open(reply, limit, permit, |opened| {
            let now = win::list();
            now.iter().find(|w| changed(before, w) && mine(w))
                // It was in front already and simply stayed there.
                .or_else(|| now.iter().find(|w| w.foreground && opened.is_some_and(|t| t > Duration::from_millis(700)) && mine(w))).map(|w| w.hwnd)
        })?;
        found.map_or(Ok(false), |h| Self::to_front(h, permit))
    }

    /// Through the Start menu, for all to see, or directly where that is not possible.
    fn launch(&self, app: &AppEntry, permit: &Permit) -> Result<(bool, String)> {
        let (limit, mine) = (Duration::from_secs(5), |w: &WindowInfo| apps::is_window_of(app, w));
        // Two apps of the same name look alike in the search.
        let only = || self.apps().iter().filter(|a| a.name.eq_ignore_ascii_case(&app.name)).count() == 1;
        if startmenu::readable() && only() && !win::list().iter().any(mine) {
            let before = windows_now();
            let entered = { let _one = self.input.lock().unwrap_or_else(PoisonError::into_inner); startmenu::enter(&startmenu::Keyboard { uia: &self.uia, person: &self.person }, &app.name, permit)? };
            // Never a second time: an app that is slow to show a window would open twice.
            tracing::debug!(entered, "opening through Start");
            if entered { return Ok((self.watch(&before, start(|| Ok(())), limit, permit, mine)?, format!("Opened {} from Start", app.name))); }
        }
        Ok((self.open_and_watch(&format!("shell:AppsFolder\\{}", app.id), limit, permit, mine)?, format!("Opened {}", app.name)))
    }

    /// Goes on in the tab in front, by typing into its address bar, when that is where the user is. None if a new tab is right.
    fn same_tab(&self, url: &str, permit: &Permit) -> Result<Option<(bool, serde_json::Value)>> {
        let Some(w) = win::list().into_iter().find(|w| w.foreground && BROWSERS.contains(&w.app.as_str())) else { return Ok(None) };
        let shown = || self.uia.browser(w.hwnd).and_then(|b| b.address);
        let Some(now) = shown() else { return Ok(None) };
        let url = &own_shop(&now, url);
        if !stays(&now, url) { return Ok(None); }
        let _one = self.input.lock().unwrap_or_else(PoisonError::into_inner);
        let in_front = || win::foreground() == win::hwnd(w.hwnd);
        if !in_front() { return Ok(None); }
        let title = w.title.clone();
        // Nothing has happened yet, so a new tab still can.
        if input::hotkey(&["ctrl".into(), "l".into()], permit).is_err() { permit.check()?; return Ok(None); }
        let give_up = || {
            if in_front() && self.uia.in_address_bar(w.hwnd) { for _ in 0..2 { input::hotkey(&["esc".into()], permit)?; } }
            Ok(None)
        };
        // Typing before the address bar has the keys would write into the page.
        if !poll(Duration::from_millis(700), || self.uia.in_address_bar(w.hwnd)) || !in_front() { return give_up(); }
        input::type_text(url, permit)?;
        // Takes away what the browser adds from its history.
        input::press(VK_DELETE, permit)?;
        if !poll(Duration::from_millis(700), || shown().is_some_and(|a| a.trim() == url)) || !self.uia.in_address_bar(w.hwnd) || !in_front() { return give_up(); }
        input::hotkey(&["enter".into()], permit)?;
        let gone = poll(Duration::from_secs(3), || permit.cancelled() || !self.uia.in_address_bar(w.hwnd));
        // The next step may be about the new page. The same search again keeps the title.
        poll(Duration::from_millis(1500), || permit.cancelled() || win::list().iter().any(|n| n.hwnd == w.hwnd && n.title != title));
        permit.check()?;
        Ok(Some((gone && in_front(), serde_json::json!({"hwnd": w.hwnd, "opened_in": "same_tab"}))))
    }

    /// Verified only once a browser shows the address in a tab or window that was not showing it before.
    fn open_url(&self, url: &str, permit: &Permit) -> Result<(bool, serde_json::Value)> {
        if let Some(done) = self.same_tab(url, permit)? { return Ok(done); }
        let Some(browser) = browser() else {
            self.open(apps::shell_open(url, permit), Duration::ZERO, permit, |opened| opened)?;
            return Ok((false, serde_json::Value::Null));
        };
        let before = windows_now();
        // A link goes to the browser window used last.
        let last = win::list().into_iter().find(|w| w.app == browser && !w.minimized).or_else(|| win::list().into_iter().find(|w| w.app == browser));
        let old = last.and_then(|w| Some((w.hwnd, self.uia.browser(w.hwnd)?)));
        // A browser that has to start first needs longer.
        let limit = Duration::from_secs(if old.is_some() { 4 } else { 10 });
        let found = self.open(apps::shell_open(url, permit), limit, permit, |opened| {
            win::list().iter().filter(|w| w.app == browser && changed(&before, w)).find_map(|w| {
                let now = self.uia.browser(w.hwnd)?;
                let how = arrived(old.as_ref().filter(|o| o.0 == w.hwnd).map(|o| &o.1), &now, !before.contains_key(&w.hwnd), url, opened.unwrap_or_default())?;
                Some((w.hwnd, how))
            })
        })?;
        let Some((hwnd, how)) = found else { return Ok((false, serde_json::Value::Null)) };
        Ok((Self::to_front(hwnd, permit)?, serde_json::json!({"hwnd": hwnd, "opened_in": how})))
    }

    /// Verified if the page in a Chromium window moved as far as it should. While a page is busy, Chromium merges all
    /// wheel notches into one event, and one event moves it by at most one screenful, so what is missing is sent again.
    fn scroll(&self, x: i32, y: i32, dx: i32, dy: i32, permit: &Permit) -> Result<(bool, String)> {
        let done = |verified| Ok((verified, "Scrolled".to_string()));
        let (x, y) = input::beside_popup(x, y);
        let h = input::window_at(x, y);
        let notch = if dy != 0 && win::is_chromium(h) { input::notch(h) } else { None };
        let start = notch.and_then(|n| Some((n, self.uia.place(win::id(h), Some((x, y)))?)));
        let way = start.map_or(0.0, |(notch, _)| f64::from(dy.clamp(-100, 100)) * notch);
        let long = start.is_some_and(|(_, s)| way.abs() >= s.view * 0.9);
        // With this much time between them, a page that is not busy takes the notches a few at a time.
        let gap = Duration::from_millis(if long { 12 } else { 1 });
        input::scroll(x, y, dx, dy, gap, permit)?;
        let Some((notch, start)) = start else { return done(false) };
        let (end, mut from, mut seen, mut since, mut moved) = (Instant::now() + Duration::from_secs(5), start.at, start.at, Instant::now(), false);
        while Instant::now() < end {
            permit.check()?;
            let Some(now) = self.uia.place(win::id(h), None) else { return done(false) };
            let missing = now.missing(start.at + way, way, notch);
            if missing == 0 { return done(now.at != start.at); }
            if (now.at - seen).abs() >= 1.0 { (seen, since, moved) = (now.at, Instant::now(), true); }
            // Exactly one screenful is what a merged event does. Otherwise browsers tell the new place up to 650 ms late,
            // and a busy page moves later still.
            let merged = long && moved && ((now.at - from).abs() - now.view).abs() < 2.0;
            if since.elapsed() > Duration::from_millis(if merged { 150 } else if moved { 700 } else if long { 1500 } else { 1000 }) {
                if !moved && seen == start.at { return Ok((false, "Scrolled, but the page did not move".into())); }
                // A short way may end early on purpose, where a page snaps into place.
                if !moved || !long { return done(!long); }
                input::scroll(x, y, 0, missing, gap, permit)?;
                (from, since, moved) = (now.at, Instant::now(), false);
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        done(false)
    }

    fn type_text(&self, text: &str, permit: &Permit) -> Result<bool> {
        let count = |t: Option<String>| t.map(|t| uia::plain(&t).matches(&uia::plain(text)).count());
        let before = count(self.uia.focused_text());
        input::type_text(text, permit)?;
        let Some(before) = before.filter(|_| !text.is_empty()) else { return Ok(false) };
        Ok(poll(Duration::from_millis(800), || count(self.uia.focused_text()).is_some_and(|n| n > before)))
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

type Before = HashMap<i64, (String, bool)>;
fn windows_now() -> Before { win::list().into_iter().map(|w| (w.hwnd, (w.title, w.foreground))).collect() }
/// New, renamed or brought to the front.
fn changed(before: &Before, w: &WindowInfo) -> bool { before.get(&w.hwnd).is_none_or(|(t, front)| *t != w.title || (w.foreground && !front)) }

/// Host of a link or of what an address bar shows, which leaves out the scheme and often "www.".
fn host(address: &str) -> String {
    let a = address.trim().to_lowercase();
    let a = a.split_once("://").map_or(a.as_str(), |(_, rest)| rest);
    let a = a.split(['/', '?', '#']).next().unwrap_or_default();
    a.strip_prefix("www.").unwrap_or(a).to_owned()
}

const BROWSERS: &[&str] = &["chrome", "msedge", "firefox", "brave", "opera", "vivaldi"];

/// A search on Amazon stays in the country's shop that is open.
fn own_shop(now: &str, url: &str) -> String {
    let shop = host(now);
    let known = shop.strip_prefix("amazon.").is_some_and(|c| ["in", "com", "co.uk", "de", "fr", "it", "es", "ca", "co.jp", "com.au", "com.br", "com.mx", "ae", "sa", "sg", "nl", "se", "pl", "com.tr", "com.be", "ie"].contains(&c));
    match url.strip_prefix("https://www.amazon.com/s?") { Some(q) if known => format!("https://www.{shop}/s?{q}"), _ => url.to_owned() }
}

/// Whether an address replaces the page in front: in an empty tab, or on the site that is open there.
/// Another site gets its own tab, and so does whatever would end a call or lose a half-written text.
/// shortcut: searches, calls and writing are known by how their addresses look; let the action say it when a site is missed.
fn stays(now: &str, url: &str) -> bool {
    let (from, to) = (host(now), host(url));
    let parts = |a: &str| { let a = a.trim().to_lowercase(); a.split_once("://").map_or(a.clone(), |(_, r)| r.to_owned()).split(['/', '?', '#', '&']).skip(1).map(str::to_owned).collect::<Vec<_>>() };
    let (here, there) = (parts(now), parts(url));
    if now.trim().is_empty() || ["chrome://newtab", "edge://newtab", "chrome://new-tab-page", "brave://newtab", "about:blank", "about:newtab"].iter().any(|n| now.trim().starts_with(n)) { return true; }
    let search = there.iter().any(|p| p == "search" || p.split_once('=').is_some_and(|(k, _)| ["q", "k", "query", "term", "_nkw", "search", "search_query", "keywords"].contains(&k)));
    // Maps lives on the same host as the web search.
    let google = |h: &str| h.starts_with("google.");
    if google(&from) && google(&to) { return search && (here.iter().all(String::is_empty) || here.first() == there.first()); }
    let busy = ["meet.", "teams.", "zoom."].iter().any(|h| from.starts_with(h) || from.contains(&format!(".{h}"))) || here.iter().any(|p| ["new", "edit", "compose", "draft", "checkout"].contains(&p.as_str()));
    from == to && !busy || search && (from == to || from.ends_with("wikipedia.org") && to.ends_with(".wikipedia.org"))
}

/// Where a link opened, or None while there is no sign of it.
fn arrived(old: Option<&uia::Browser>, now: &uia::Browser, new_window: bool, url: &str, waited: Duration) -> Option<&'static str> {
    let shown = host(now.address.as_deref()?);
    let how = if new_window { "new_window" }
        else if old.is_some_and(|o| now.tabs > o.tabs) { "new_tab" }
        else if old.is_some_and(|o| o.address != now.address) { "same_tab" } else { return None };
    // Another host is a redirect if it stays; in a new window with several tabs it can be one from the last session.
    let redirected = waited > Duration::from_millis(1500) && (!new_window || now.tabs <= 1) && shown.contains('.') && !shown.contains(' ');
    (shown == host(url) || redirected).then_some(how)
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
        let _touch = scene::Touched(&self.scene);
        let mut data = serde_json::Value::Null;
        let one_at_a_time = || self.input.lock().unwrap_or_else(PoisonError::into_inner);
        let (verified, detail) = match action {
            Action::OpenUrl { url: action_url } => {
                let url = valid_url(action_url)?;
                let ok;
                (ok, data) = self.open_url(url, permit)?;
                (ok, format!("Opened {url}"))
            }
            Action::LaunchApp { app_id, .. } => {
                let apps = self.apps();
                let app = apps.iter().find(|a| a.id == *app_id).ok_or_else(|| anyhow!("that app is not installed"))?;
                self.launch(app, permit)?
            }
            Action::OpenPath { path } => {
                let p = skyfall_core::clean_path(path)?;
                ensure!(p.exists(), "{} does not exist", p.display());
                let name = p.file_stem().unwrap_or(p.as_os_str()).to_string_lossy().to_lowercase();
                let ok = self.open_and_watch(&p.to_string_lossy(), Duration::from_secs(4), permit, |w| w.title.to_lowercase().contains(&name))?;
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
                // Typed line breaks press Enter, which may send, and nobody was asked about that.
                ensure!(!text.contains(['\n', '\r', '\t']) || matches!(acted, uia::Acted::Done { .. }), "this field only takes typed text, where a line break may send it; click it and use type_text, which asks the user first");
                self.element(*hwnd, acted, permit, |_| {
                    ensure!(self.uia.is_focused(*hwnd, *element), "that field did not accept the keyboard focus");
                    input::hotkey(&["ctrl".into(), "a".into()], permit)?;
                    if text.is_empty() { input::press(VK_DELETE, permit)?; } else { input::type_text(text, permit)?; }
                    let uia = &self.uia;
                    Ok(poll(Duration::from_millis(500), || uia.holds(*hwnd, *element, text) || uia.focused_text().is_some_and(|t| uia::same_text(&t, text))))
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
                self.scroll(*x, *y, *dx, *dy, permit)?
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
            Action::Record { .. } => bail!("a recording needs to know the private apps"),
        };
        Ok(Outcome { verified, detail, data })
    }

    fn inspect(&self, hwnd: i64) -> Result<Vec<UiElement>> {
        win::ensure_user_window(win::hwnd(hwnd))?;
        self.scene.person_touched(self.person.last());
        if let Some(known) = self.scene.inspect(hwnd) { return Ok(known); }
        Ok(self.uia.book.tell(hwnd, &self.uia.inspect(hwnd)?))
    }
    fn element_at(&self, x: i32, y: i32) -> Result<Option<UiElement>> { self.uia.at(x, y) }
    fn focused_element(&self) -> Result<Option<UiElement>> { self.uia.focused() }
    fn selected_text(&self) -> Result<Option<String>> { self.uia.selected_text() }
    fn monitors(&self) -> Vec<Monitor> { shot::monitors() }
    fn screenshot(&self, target: ShotTarget, max_edge: u32, excluded: &[String]) -> Result<Screenshot> { shot::take(target, max_edge, excluded, 0)?.1.ok_or_else(|| anyhow!("no picture")) }
    fn screenshot_since(&self, target: ShotTarget, max_edge: u32, excluded: &[String], last: u64) -> Result<(u64, Option<Screenshot>)> { shot::take(target, max_edge, excluded, last) }
    fn record(&self, target: ShotTarget, area: Option<Rect>, seconds: u32, excluded: &[String], permit: &Permit) -> Result<Outcome> { record::keep(target, area, seconds, excluded, permit) }
    fn photo(&self, max_edge: u32, permit: &Permit) -> Result<Screenshot> { camera::take(max_edge, permit) }
    fn changes(&self, since: u64, private: &[String], wait: Duration) -> Result<Changes> { self.scene.person_touched(self.person.last()); Ok(self.scene.changes(since, private, wait)) }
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
    fn the_same_site_or_an_empty_tab_keeps_the_tab() {
        let find = "https://www.youtube.com/results?search_query=mr%20beast";
        for (now, url) in [("youtube.com/watch?v=1", find), ("https://www.youtube.com/", find), ("google.co.in/search?q=a", "https://www.google.com/search?q=cats"), ("", "https://github.com"), ("chrome://newtab/", find),
            ("amazon.com/dp/1", "https://www.amazon.com/s?k=lamp"), ("wikipedia.org", "https://en.wikipedia.org/w/index.php?search=cat"), ("google.com", "https://www.google.com/search?q=a"),
            ("mail.google.com/mail/u/0/#inbox", "https://mail.google.com/mail/u/0/#search/a"),
            ("https://www.chess.com/home", "https://chess.com/learn"), ("youtube.com", "https://www.youtube.com/watch?v=2")] { assert!(stays(now, url), "{now} {url}"); }
        let shoes = "https://www.amazon.com/s?k=a";
        assert_eq!((own_shop("www.amazon.in/dp/1", shoes), own_shop("amazon.evil.com", shoes)), ("https://www.amazon.in/s?k=a".to_owned(), shoes.to_owned()));
        for (now, url) in [("youtube.com/watch?v=1", "https://www.google.com/search?q=cats"), ("meet.google.com/abc", "https://www.google.com/search?q=a"), ("meet.google.com/abc", "https://meet.google.com/landing"), ("chess.com", "https://lichess.org/learn"),
            ("youtube.com.evil.example", find), ("google.com/maps/dir/a/b", "https://www.google.com/search?q=a"), ("github.com/a/b/issues/new", "https://github.com/elastic/elasticsearch")] { assert!(!stays(now, url), "{now} {url}"); }
    }

    #[test]
    fn a_link_counts_as_open_only_when_the_browser_shows_it() {
        let b = |a: &str, tabs| uia::Browser { address: Some(a.into()), tabs };
        let (old, url, soon, late) = (b("news.site/today", 3), "https://www.Example.com/a?b", Duration::from_millis(50), Duration::from_secs(2));
        assert_eq!(arrived(Some(&old), &b("example.com/a?b", 4), false, url, soon), Some("new_tab"));
        assert_eq!(arrived(Some(&old), &b("example.com", 3), false, url, soon), Some("same_tab"));
        assert_eq!(arrived(None, &b("https://example.com/", 1), true, url, soon), Some("new_window"));
        assert_eq!(arrived(Some(&old), &old, false, url, late), None, "only the title of the old page changed");
        assert_eq!(arrived(Some(&old), &b("", 4), false, url, late), None, "still an empty tab");
        assert_eq!((arrived(Some(&old), &b("consent.other.org/x", 4), false, url, soon), arrived(Some(&old), &b("consent.other.org/x", 4), false, url, late)), (None, Some("new_tab")));
        assert_eq!((arrived(None, &b("old.session.com", 9), true, url, late), arrived(None, &b("sso.example.org", 1), true, url, late)), (None, Some("new_window")), "a restored tab, a redirect");
        assert_eq!(arrived(Some(&old), &uia::Browser { address: None, tabs: 4 }, false, url, late), None);
    }

    #[test]
    fn only_plain_web_links() {
        assert!(valid_url(" HTTPS://example.com/a?b=c ").is_ok());
        for bad in ["file:///c:/x", "https://", "https://a.com/ --flag", "javascript:1", "https://a\"b", "example.com"] { assert!(valid_url(bad).is_err(), "{bad}"); }
    }
}
