//! The computer: Skyjet's Windows implementation of `Desktop`.
mod apps;
mod audio;
mod camera;
pub mod capture;
mod convert;
mod files;
pub use files::folders;
pub mod guard;
pub mod hotkeys;
mod input;
mod light;
mod office;
#[cfg(test)]
mod live;
mod record;
mod scene;
mod shot;
mod startmenu;
pub mod taskbar;
mod uia;
pub mod watch;
pub mod web;
mod win;

use skyfall_core::lock;
use anyhow::{Context, Result, anyhow, bail, ensure};
use skyfall_core::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel}},
    time::{Duration, Instant},
};
use windows::Win32::{
    System::Com::{COINIT_APARTMENTTHREADED, CoIncrementMTAUsage, CoInitializeEx, CoUninitialize},
    UI::{
        HiDpi::{AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetThreadDpiAwarenessContext, SetProcessDpiAwarenessContext},
        Input::KeyboardAndMouse::{VK_BACK, VK_DELETE},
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

/// The two letters of the user's country, such as "IN". The format of money and dates tells it best; the region in Windows' settings is
/// often left wrong, so that counts only where the format is American, as it is by default.
pub fn country() -> String {
    use windows::Win32::Globalization::{GetUserDefaultGeoName, GetUserDefaultLocaleName};
    let text = |b: &[u16], n: i32| String::from_utf16_lossy(&b[..n.max(1) as usize - 1]);
    let (mut locale, mut region) = ([0; 85], [0; 16]);
    let (l, r) = unsafe { (GetUserDefaultLocaleName(&mut locale), GetUserDefaultGeoName(&mut region)) };
    country_of(&text(&locale, l), &text(&region, r))
}
fn country_of(locale: &str, region: &str) -> String {
    let two = |s: &&str| s.len() == 2 && s.bytes().all(|b| b.is_ascii_uppercase());
    locale.split('-').skip(1).find(two).filter(|c| *c != "US").or(Some(region).filter(two)).unwrap_or_default().into()
}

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
        web::web();
        let apps = Arc::<apps::Registry>::default();
        apps.refresh();
        let book = uia::Book::default();
        Ok(Arc::new(Self { apps, scene: scene::Scene::new(book.clone()), uia: uia::Uia::new(book), input: Mutex::new(()), person: watch::UserInput::watch()? }))
    }

    /// Calls `f` when the person steers the mouse, clicks, scrolls or presses a key, within milliseconds and then at most
    /// every 100 ms while it goes on. Skyjet's own input and shortcuts and a knocked mouse do not count.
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
        if apps::is_page(app) { return Ok((self.open_and_watch(&app.id, limit, permit, mine)?, format!("Opened {}", app.name))); }
        // Two apps of the same name look alike in the search.
        let only = || self.apps().iter().filter(|a| a.name.eq_ignore_ascii_case(&app.name)).count() == 1;
        let new = !win::list().iter().any(|w| w.app == "notepad");
        if startmenu::readable() && only() && !win::list().iter().any(mine) {
            let before = windows_now();
            let entered = { let _one = lock(&self.input); startmenu::enter(&startmenu::Keyboard { uia: &self.uia, person: &self.person }, &app.name, permit)? };
            // Never a second time: an app that is slow to show a window would open twice.
            tracing::debug!(entered, "opening through Start");
            if entered { return Ok((self.watch(&before, start(|| Ok(())), limit, permit, mine)? && (!new || self.empty_note(permit)?), format!("Opened {} from Start", app.name))); }
        }
        Ok((self.open_and_watch(&format!("shell:AppsFolder\\{}", app.id), limit, permit, mine)? && (!new || self.empty_note(permit)?), format!("Opened {}", app.name)))
    }

    /// Notepad starts with the tabs of the last time. If one of them is in front, an empty one is put before it, so that
    /// nothing gets typed into an old file. False if that did not work.
    /// shortcut: "Untitled" is English, as `startmenu::readable`; elsewhere Notepad stays as it opened, until its titles are known.
    fn empty_note(&self, permit: &Permit) -> Result<bool> {
        let Some(w) = win::list().into_iter().find(|w| w.foreground && w.app == "notepad").filter(|_| startmenu::readable()) else { return Ok(true) };
        let (h, step) = (win::hwnd(w.hwnd), permit.until_takeover(permit.takeovers()));
        // The old tabs may come a moment after the window.
        let (begun, mut title, mut since) = (Instant::now(), w.title, Instant::now());
        while since.elapsed() < Duration::from_millis(300) && begun.elapsed() < Duration::from_millis(1500) {
            permit.check()?;
            std::thread::sleep(Duration::from_millis(10));
            let now = win::title(h);
            if now != title { (title, since) = (now, Instant::now()); }
        }
        if !old_note(&title) { return Ok(true); }
        let _one = lock(&self.input);
        if win::foreground() != h || input::hotkey(&["ctrl".into(), "n".into()], &step).is_err() { permit.check()?; return Ok(false); }
        Ok(poll(Duration::from_millis(1500), || permit.cancelled() || !old_note(&win::title(h))) && win::foreground() == h)
    }

    /// Goes on in the tab in front, by typing into its address bar, when that is where the user is. None if a new tab is right.
    fn same_tab(&self, url: &str, permit: &Permit) -> Result<Option<(bool, serde_json::Value)>> {
        let Some(w) = win::list().into_iter().find(|w| w.foreground && BROWSERS.contains(&w.app.as_str())) else { return Ok(None) };
        let Some(now) = self.uia.browser(w.hwnd).and_then(|b| b.address) else { return Ok(None) };
        let url = &own_shop(&now, url);
        if !stays(&now, url) { return Ok(None); }
        self.type_address(w.hwnd, url, None, permit)
    }

    fn go_on_here(&self, url: &str, permit: &Permit) -> Result<Option<(bool, serde_json::Value)>> {
        let Some(w) = win::list().into_iter().find(|w| w.foreground && BROWSERS.contains(&w.app.as_str())) else { return Ok(None) };
        let Some(now) = self.uia.browser(w.hwnd).and_then(|b| b.address) else { return Ok(None) };
        if busy(&now) { return Ok(None); }
        self.type_address(w.hwnd, &own_shop(&now, url), None, permit)
    }

    /// In a new tab of the browser window in front, or else of the topmost one of the default browser: a link given to
    /// Windows goes to the window used last, which may be another one. None if it has to go that way.
    fn new_tab(&self, url: &str, browser: Option<&str>, permit: &Permit) -> Result<Option<(bool, serde_json::Value)>> {
        let usable = |w: &WindowInfo| !w.minimized && BROWSERS.contains(&w.app.as_str()) && (w.foreground || Some(w.app.as_str()) == browser);
        // A window of a web app has no tabs, nor has one in full screen.
        let tabbed = |w: WindowInfo| self.uia.browser(w.hwnd).filter(|b| b.tabs > 0 && b.address.is_some()).map(|b| (w.hwnd, b.tabs));
        let Some((h, tabs)) = win::list().into_iter().filter(usable).find_map(tabbed) else { return Ok(None) };
        if !win::focus(win::hwnd(h), permit).unwrap_or(false) { permit.check()?; return Ok(None); }
        self.type_address(h, url, Some(tabs), permit)
    }

    /// Types into the address bar of the window in front, in a new tab if told how many there are. None if that is not
    /// possible; a new tab that came all the same stays, because closing one could hit the user's.
    fn type_address(&self, h: i64, url: &str, tabs: Option<usize>, permit: &Permit) -> Result<Option<(bool, serde_json::Value)>> {
        let _one = lock(&self.input);
        let hands = permit.takeovers();
        let in_front = || win::foreground() == win::hwnd(h);
        let mine = || in_front() && permit.takeovers() == hands;
        if !mine() { return Ok(None); }
        // Nothing has happened yet, so another way is still open.
        if input::hotkey(&["ctrl".into(), if tabs.is_some() { "t" } else { "l" }.into()], permit).is_err() { permit.check()?; return Ok(None); }
        // Typing before the address bar has the keys would write into the page, and before the new tab is there, into the old one.
        let ready = || tabs.is_none_or(|n| self.uia.browser(h).is_some_and(|b| b.tabs > n)) && self.uia.in_address_bar(h);
        let give_up = |at: &str| {
            let now = self.uia.browser(h);
            tracing::warn!("the address bar was given up {at}: in front {}, hands still {}, tabs {tabs:?} then {:?}, address bar {}, as typed {}", in_front(), permit.takeovers() == hands, now.as_ref().map(|b| b.tabs),
                self.uia.in_address_bar(h), now.and_then(|b| b.address).is_some_and(|a| a.trim() == url));
            if mine() && ready() { for _ in 0..2 { input::hotkey(&["esc".into()], permit)?; } }
            Ok(None)
        };
        // Long, because one look at the browser can take 0.7 s beside a heavy page, and giving up leaves a tab too many.
        if !poll(Duration::from_secs(3), || permit.cancelled() || !mine() || ready()) || !mine() { return give_up("before typing"); }
        input::type_text(win::hwnd(h), url, permit)?;
        // Takes away what the browser adds from its history.
        input::press_in(win::hwnd(h), VK_DELETE, permit)?;
        if !poll(Duration::from_secs(3), || permit.cancelled() || !mine() || self.uia.browser(h).and_then(|b| b.address).is_some_and(|a| a.trim() == url)) || !self.uia.in_address_bar(h) || !mine() { return give_up("after typing"); }
        let title = win::title(win::hwnd(h));
        input::hotkey(&["enter".into()], permit)?;
        let gone = poll(Duration::from_secs(3), || permit.cancelled() || !self.uia.in_address_bar(h));
        // The next step may be about the new page. The same search again keeps the title.
        poll(Duration::from_millis(1500), || permit.cancelled() || win::title(win::hwnd(h)) != title);
        permit.check()?;
        Ok(Some((gone && in_front(), serde_json::json!({"hwnd": h, "opened_in": if tabs.is_some() { "new_tab" } else { "same_tab" }}))))
    }

    /// Goes to a tab that shows the site already, if only the site was asked for. None if there is none, or if the site is in front.
    /// shortcut: a window that is minimized may not tell its tabs, and then the link opens as usual; restore it first when that is missed.
    fn existing_tab(&self, url: &str, browser: &str, permit: &Permit) -> Result<Option<(bool, serde_json::Value)>> {
        if !front_page(url) {
            if !is_search(url) { return Ok(None); }
            // Only tabs that are shown already tell their address; looking at the others would flick through them.
            let other = win::list().into_iter().filter(|w| w.app == browser && !w.foreground && !w.minimized).find_map(|w| Some((w.hwnd, self.uia.browser(w.hwnd)?.address.filter(|now| search_tab(now, url))?)));
            let Some((h, now)) = other else { return Ok(None) };
            if !win::focus(win::hwnd(h), permit)? { return Ok(None); }
            return Ok(self.type_address(h, &own_shop(&now, url), None, permit)?.map(|(ok, _)| (ok, serde_json::json!({"hwnd": h, "opened_in": "existing_tab", "was": null}))));
        }
        for w in win::list().into_iter().filter(|w| w.app == browser) {
            // The number of the tab it leaves in the window in front: the key that goes back to it.
            // shortcut: browsers have such keys for eight tabs; from the ninth on, going back is up to the caller.
            let mut was = None;
            let Some((now, tabs)) = self.uia.tabs(w.hwnd) else { continue };
            let there = |b: uia::Browser| b.address.is_some_and(|a| on_site(&a, url));
            if there(now) { if w.foreground { return Ok(None); } } else {
                let named: Vec<usize> = (0..tabs.len()).filter(|i| titled(&tabs[*i].name, url)).collect();
                if named.is_empty() { continue; }
                let Some(old) = self.uia.selected(&tabs) else { continue };
                let Some(new) = named.into_iter().find(|i| *i != old) else { continue };
                let _one = lock(&self.input);
                let hands = permit.takeovers();
                // A title is only a hint; the address decides.
                let right = self.uia.select(&tabs[new], permit).is_ok() && poll(Duration::from_millis(700), || permit.cancelled() || self.uia.browser(w.hwnd).is_some_and(there)) && !permit.cancelled();
                if !right {
                    // Also after a stop, whose permit allows nothing any more. After a takeover the tabs are the person's.
                    if permit.takeovers() == hands { let _ = self.uia.select(&tabs[old], &Gate::new().permit()); }
                    permit.check()?;
                    return Ok(None);
                }
                if w.foreground { was = Some(old + 1); }
            }
            return Ok(Some((win::focus(win::hwnd(w.hwnd), permit)?, serde_json::json!({"hwnd": w.hwnd, "opened_in": "existing_tab", "was": was}))));
        }
        Ok(None)
    }

    /// The same through the browser extension, which knows the address of every tab and also finds the very page of a longer link.
    /// None without it, and for tabs it cannot see.
    fn open_tab(&self, url: &str, browser: &str, permit: &Permit) -> Result<Option<(bool, serde_json::Value)>> {
        let tabs = web::web().tabs();
        let front = win::id(win::foreground());
        let Some(tab) = pick_tab(tabs.iter().filter(|t| t.app() == browser).map(|t| (t.address.as_str(), t.active && t.hwnd == Some(front))), url).and_then(|n| tabs.iter().filter(|t| t.app() == browser).nth(n)) else { return Ok(None) };
        let shown = self.show_tab(tab, &tabs, permit).or_else(|_| { permit.check()?; anyhow::Ok(None) })?;
        if !search_tab(&tab.address, url) { return Ok(shown); }
        // Another search goes on in that tab. Going back still leads to where the user was.
        let Some((true, data)) = shown else { return Ok(None) };
        let Some(hwnd) = data["hwnd"].as_i64() else { return Ok(None) };
        Ok(self.type_address(hwnd, &own_shop(&tab.address, url), None, permit)?.map(|(ok, _)| (ok, data)))
    }
    fn show_tab(&self, tab: &web::Tab, all: &[web::Tab], permit: &Permit) -> Result<Option<(bool, serde_json::Value)>> {
        let _one = lock(&self.input);
        let front = win::id(win::foreground());
        let Some(hwnd) = web::web().go(tab, permit)? else { return Ok(None) };
        // As in `existing_tab`; 0 if the tab it leaves is not known.
        let was = (hwnd == front).then(|| all.iter().find(|t| t.active && t.beside(tab)).map_or(0, |t| t.index + 1));
        Ok(Some((win::focus(win::hwnd(hwnd), permit)?, serde_json::json!({"hwnd": hwnd, "opened_in": "existing_tab", "was": was}))))
    }

    /// Verified only once a browser shows the address in a tab or window that was not showing it before.
    fn open_url(&self, url: &str, permit: &Permit) -> Result<(bool, serde_json::Value)> {
        if let Some(done) = self.same_tab(url, permit)? { return Ok(done); }
        let browser = browser();
        if let Some(b) = &browser && let Some(done) = self.open_tab(url, b, permit)? { return Ok(done); }
        if let Some(b) = &browser && let Some(done) = self.existing_tab(url, b, permit)? { return Ok(done); }
        if let Some(done) = self.new_tab(url, browser.as_deref(), permit)? { return Ok(done); }
        // The new tab may have come too late to be typed into. Then it is in front now, empty, and the link belongs there.
        if let Some(done) = self.same_tab(url, permit)? { return Ok(done); }
        let Some(browser) = browser else {
            self.open(apps::shell_open(url, permit), Duration::ZERO, permit, |opened| opened)?;
            return Ok((false, serde_json::Value::Null));
        };
        let before = windows_now();
        // A link goes to the browser window used last.
        let last = win::list().into_iter().filter(|w| w.app == browser).min_by_key(|w| w.minimized);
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

    /// Presses exactly this element of a page. The page gives it the focus, then Windows presses what has the focus, or the mouse
    /// does, because pages trust only such presses. One that would land on anything else is stopped in the page.
    fn press_on_page(&self, hwnd: i64, e: &web::Ref, name: &str, permit: &Permit) -> Result<(bool, String)> {
        permit.check()?;
        let hit = || e.ask("pressed", name, "").ok().and_then(|r| r["hit"].as_bool());
        if e.ask("press", name, "")?["focused"] == true && let Some(uia::Acted::Done { verified, detail }) = self.uia.press_focused(hwnd, name, permit)? {
            let hit = hit();
            if hit != Some(false) { return Ok((verified || hit == Some(true), detail)); }
        }
        ensure!(win::focus(win::hwnd(hwnd), permit)?, "could not bring the window of \"{name}\" to the front");
        let at = e.ask("press", name, "")?["point"].take();
        let (Some(x), Some(y)) = (at[0].as_f64(), at[1].as_f64()) else { bail!("something covers \"{name}\"") };
        let (x, y) = web::web().on_screen(hwnd, e, x, y)?;
        ensure!(input::window_at(x, y) == win::hwnd(hwnd), "something covers \"{name}\"");
        // A frame does not know what its page puts over it.
        if e.in_frame() { ensure!(self.uia.at(x, y)?.is_some_and(|u| u.name.trim() == name), "something covers \"{name}\""); }
        input::click(x, y, MouseButton::Left, 1, permit)?;
        let hit = hit();
        ensure!(hit != Some(false), "something else came in the way of \"{name}\", so nothing was pressed; inspect the window again");
        Ok((hit == Some(true), format!("Used \"{name}\"")))
    }

    fn fill_on_page(&self, hwnd: i64, e: &web::Ref, name: &str, text: &str, permit: &Permit) -> Result<(bool, String)> {
        permit.check()?;
        let done = |v| Ok((v, format!("Set \"{name}\"")));
        let r = e.ask("text", name, text)?;
        if r["done"] == true { return done(true); }
        // Some editors take only keys.
        ensure!(r["focused"] == true, "\"{name}\" did not accept the keyboard focus");
        ensure!(!text.contains(['\n', '\r', '\t']), "this field only takes typed text, where a line break may send it; click it and use type_text, which asks the user first");
        ensure!(win::focus(win::hwnd(hwnd), permit)?, "could not bring the window of \"{name}\" to the front");
        ensure!(!self.uia.in_address_bar(hwnd), "that field did not accept the keyboard focus");
        input::hotkey(&["ctrl".into(), "a".into()], permit)?;
        if text.is_empty() { input::press_in(win::hwnd(hwnd), VK_DELETE, permit)?; } else { input::type_text(win::hwnd(hwnd), text, permit)?; }
        done(poll(Duration::from_millis(500), || e.ask("holds", name, text).is_ok_and(|r| r["done"] == true)))
    }

    /// Verified if the page in a Chromium window moved as far as it should. While a page is busy, Chromium merges all
    /// wheel notches into one event, and one event moves it by at most one screenful, so what is missing is sent again.
    fn scroll(&self, x: i32, y: i32, dx: i32, dy: i32, permit: &Permit) -> Result<(bool, String)> {
        let done = |verified| Ok((verified, "Scrolled".to_string()));
        let (x, y) = input::beside_popup(x, y);
        let h = input::window_at(x, y);
        let notch = if dy != 0 && win::is_chromium(h) { input::notch(h) } else { None };
        // Through the extension at once, and the page says itself whether it moved.
        if let Some(n) = notch && win::ensure_controllable(h).is_ok() && let Some(moved) = web::web().scroll(win::id(h), (x, y), (f64::from(dx.clamp(-100, 100)) * n, f64::from(dy.clamp(-100, 100)) * n), permit)? {
            return Ok((moved, if moved { "Scrolled" } else { "Scrolled, but the page did not move" }.into()));
        }
        permit.check()?;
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
        // The window that was judged. Reading its text may take long enough for another one to come up.
        let target = win::foreground();
        let count = |t: Option<String>| t.map(|t| uia::plain(&t).matches(&uia::plain(text)).count());
        let before = count(self.uia.focused_text());
        input::type_text(target, text, permit)?;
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
            uia::Acted::ByHand { at, name, .. } => {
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

/// A site without a path, query or fragment.
fn front_page(address: &str) -> bool {
    let a = address.trim();
    let a = a.split_once("://").map_or(a, |(_, rest)| rest);
    a.find(['/', '?', '#']).is_none_or(|i| &a[i..] == "/")
}

/// Whether what an address bar shows is the site of a link to a front page. Google's host has other things on it, such as Maps.
fn on_site(now: &str, url: &str) -> bool { host(now) == host(url) && (!host(url).starts_with("google.") || front_page(now)) }

fn is_search(address: &str) -> bool { address_parts(address).iter().any(|p| p == "search" || p.split_once('=').is_some_and(|(k, _)| ["q", "k", "query", "term", "_nkw", "search", "search_query", "keywords"].contains(&k))) }
/// Whether a search may go into the tab that shows `now`: the same site with its front page or results of the same kind. A product keeps the
/// words it was found with in its address, and a mail those of its search, so the whole way to the page counts.
fn search_tab(now: &str, url: &str) -> bool {
    let url = own_shop(now, url);
    let way = |a: &str| {
        let a = a.trim().to_lowercase();
        let all: Vec<String> = a.split_once("://").map_or(a.as_str(), |(_, r)| r).split('?').next().unwrap_or_default().split(['/', '#']).skip(1).filter(|p| !p.is_empty()).map(str::to_owned).collect();
        let end = all.iter().position(|p| p == "search").map_or(all.len(), |n| n + 1);
        (all.len(), all[..end].to_vec())
    };
    is_search(&url) && !url.ends_with('#') && host(now) == host(&url) && (front_page(now) || is_search(now) && way(now) == way(&url))
}

/// Which of these tabs, used last first, a link goes to: one of the site, for a search one that it may replace, or for a longer link one with that very page.
/// None also if the site is in front already. The flag says that a tab is the one in front.
fn pick_tab<'a>(tabs: impl Iterator<Item = (&'a str, bool)>, url: &str) -> Option<usize> {
    let bare = |a: &str| { let a = a.trim(); let a = a.split_once("://").map_or(a, |(_, r)| r); a.strip_prefix("www.").unwrap_or(a).trim_end_matches('/').to_owned() };
    let fits: Vec<(usize, bool)> = tabs.enumerate().filter(|(_, (a, _))| if front_page(url) { on_site(a, url) } else { bare(a) == bare(url) || search_tab(a, url) }).map(|(n, (_, front))| (n, front)).collect();
    fits.first().filter(|_| !fits.iter().any(|f| f.1)).map(|f| f.0)
}

/// Whether a tab's title looks like a page of the site: its name stands last ("lofi - YouTube"), or first before a slogan.
/// shortcut: sites whose titles do not have the name of their address are missed; add theirs to `names`.
fn titled(title: &str, url: &str) -> bool {
    let squash = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let host = host(url);
    let labels: Vec<&str> = host.split('.').collect();
    let n = labels.len();
    // "amazon.co.uk" is Amazon, not "co".
    let end = n - if n > 2 && ["co", "com", "org", "net", "ac", "gov"].contains(&labels[n - 2]) { 2 } else { 1 };
    if end == 0 { return false; }
    let mut names = vec![squash(&host), match &labels[..end - 1] { [] | ["web" | "app" | "open" | "m"] => labels[end - 1].into(), sub => format!("{}{}", labels[end - 1], sub.concat()) }];
    match host.as_str() { "mail.google.com" => names.push("gmail".into()), "outlook.live.com" | "outlook.office.com" => names.push("outlook".into()), _ => {} }

    let words: Vec<&str> = title.split_whitespace().collect();
    let mut parts: Vec<&[&str]> = words.split(|w| matches!(*w, "-" | "–" | "—" | "|" | "·" | "•" | "/" | ":")).collect();
    // Without the count of what is new: "(3) YouTube".
    let key = |p: &[&str]| squash(&p[usize::from(p.first().is_some_and(|w| w.starts_with('(') && w.ends_with(')')))..].concat());
    // Browsers add what a tab is doing.
    let state = |k: &str| ["audioplaying", "audiomuted", "pinned", "sleeping"].contains(&k) || k.contains("memoryusage") || k.starts_with(|c: char| c.is_ascii_digit()) && (k.ends_with("mb") || k.ends_with("gb"));
    while parts.len() > 1 && parts.last().is_some_and(|p| state(&key(p))) { parts.pop(); }
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else { return false };
    let is = |p: &[&str]| names.contains(&key(p));
    // "YouTube - Wikipedia" and "youtube - Google Search" are about the site.
    is(last) || last.last().is_some_and(|w| squash(w) == names[0]) || is(first) && last.len() > 2 && !key(last).contains("search")
}

/// Whether Notepad shows something other than a new note.
fn old_note(title: &str) -> bool { !title.starts_with("Untitled") }

const BROWSERS: &[&str] = &["chrome", "msedge", "firefox", "brave", "opera", "vivaldi"];

/// A search on Amazon stays in the country's shop that is open.
fn own_shop(now: &str, url: &str) -> String {
    let shop = host(now);
    let known = shop.strip_prefix("amazon.").is_some_and(|c| ["in", "com", "co.uk", "de", "fr", "it", "es", "ca", "co.jp", "com.au", "com.br", "com.mx", "ae", "sa", "sg", "nl", "se", "pl", "com.tr", "com.be", "ie"].contains(&c));
    match url.strip_prefix("https://www.amazon.com/s?") { Some(q) if known => format!("https://www.{shop}/s?{q}"), _ => url.to_owned() }
}

/// The parts of an address after the host, in small letters.
fn address_parts(a: &str) -> Vec<String> { let a = a.trim().to_lowercase(); a.split_once("://").map_or(a.clone(), |(_, r)| r.to_owned()).split(['/', '?', '#', '&']).skip(1).map(str::to_owned).collect() }
/// A call, or a text that may be half-written.
fn busy(now: &str) -> bool {
    let from = host(now);
    ["meet.", "teams.", "zoom."].iter().any(|h| from.starts_with(h) || from.contains(&format!(".{h}"))) || address_parts(now).iter().any(|p| ["new", "edit", "compose", "draft", "checkout"].contains(&p.split('=').next().unwrap_or_default()))
}

/// Whether an address replaces the page in front: in an empty tab, or on the site that is open there.
/// Another site gets its own tab, and so does whatever would end a call or lose a half-written text.
/// shortcut: searches, calls and writing are known by how their addresses look; let the action say it when a site is missed.
fn stays(now: &str, url: &str) -> bool {
    let (from, to) = (host(now), host(url));
    let (here, there) = (address_parts(now), address_parts(url));
    if now.trim().is_empty() || ["chrome://newtab", "edge://newtab", "chrome://new-tab-page", "brave://newtab", "about:blank", "about:newtab"].iter().any(|n| now.trim().starts_with(n)) { return true; }
    let search = is_search(url);
    // Maps lives on the same host as the web search.
    let google = |h: &str| h.starts_with("google.");
    if google(&from) && google(&to) { return search && (here.iter().all(String::is_empty) || here.first() == there.first()); }
    from == to && !busy(now) || search && (from == to || from.ends_with("wikipedia.org") && to.ends_with(".wikipedia.org"))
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

/// The window used before the current one. Skyjet's own windows are in neither list, so with
/// Skyjet in front the "current" window is the one the user came from.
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

    fn open_here(&self, url: &str, permit: &Permit) -> Result<Option<Outcome>> {
        permit.check()?;
        let _touch = self.scene.touch();
        let url = valid_url(url)?;
        Ok(self.go_on_here(url, permit)?.map(|(verified, data)| Outcome { verified, detail: format!("Opened {url}"), data }))
    }

    fn execute(&self, action: &Action, permit: &Permit) -> Result<Outcome> {
        permit.check()?;
        let _touch = self.scene.touch();
        let mut data = serde_json::Value::Null;
        let one_at_a_time = || lock(&self.input);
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
            Action::FocusWindow { hwnd, title } => {
                // With the title of another of its tabs, that one is meant. Long ones were cut off for the AI.
                let meant = |t: &web::Tab| t.hwnd == Some(*hwnd) && !t.active && title.strip_suffix('…').map_or(t.title == *title, |cut| t.title.starts_with(cut));
                let tabs = if title.is_empty() || !win::is_chromium(win::hwnd(*hwnd)) { vec![] } else { web::web().tabs() };
                let ok;
                (ok, data) = match tabs.iter().find(|t| meant(t)) {
                    Some(t) if !win::title(win::hwnd(*hwnd)).starts_with(title) => { win::ensure_user_window(win::hwnd(*hwnd))?; self.show_tab(t, &tabs, permit)?.ok_or_else(|| anyhow!("could not tell whether that tab came to the front"))? }
                    _ => (win::focus(win::hwnd(*hwnd), permit)?, serde_json::Value::Null),
                };
                (ok, format!("Switched to {title}"))
            }
            Action::PreviousWindow => self.previous_window(permit)?,
            Action::Window { op, hwnd } => {
                let _one = matches!(op, WindowOp::SnapLeft | WindowOp::SnapRight).then(one_at_a_time);
                win::operate(*op, *hwnd, permit)?
            }
            Action::Volume { op } => audio::volume(*op, permit)?,
            Action::Brightness { op } => light::brightness(*op, permit)?,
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
                if let Some((e, name)) = self.uia.book.on_page(*hwnd, *element) { self.press_on_page(*hwnd, &e, &name, permit)? } else {
                    let acted = self.uia.invoke(*hwnd, *element, permit)?;
                    self.element(*hwnd, acted, permit, |(x, y)| {
                        ensure!(input::window_at(x, y) == win::hwnd(*hwnd), "something covers that element");
                        input::click(x, y, MouseButton::Left, 1, permit)?;
                        Ok(false)
                    })?
                }
            }
            Action::SetElementText { hwnd, element, text } => {
                let _one = one_at_a_time();
                win::ensure_user_window(win::hwnd(*hwnd))?;
                win::ensure_controllable(win::hwnd(*hwnd))?;
                if let Some((e, name)) = self.uia.book.on_page(*hwnd, *element) { self.fill_on_page(*hwnd, &e, &name, text, permit)? } else {
                    let acted = self.uia.set_text(*hwnd, *element, text.clone(), permit)?;
                    let filled = matches!(acted, uia::Acted::ByHand { filled: true, .. });
                    // Typed line breaks press Enter, which may send, and nobody was asked about that.
                    ensure!(!text.contains(['\n', '\r', '\t']) || filled || matches!(acted, uia::Acted::Done { .. }), "this field only takes typed text, where a line break may send it; click it and use type_text, which asks the user first");
                    self.element(*hwnd, acted, permit, |_| {
                        ensure!(self.uia.is_focused(*hwnd, *element), "that field did not accept the keyboard focus");
                        if filled {
                            // A letter more and less, by real keys.
                            input::hotkey(&["ctrl".into(), "end".into()], permit)?;
                            input::type_text(win::hwnd(*hwnd), " ", permit)?;
                            input::press_in(win::hwnd(*hwnd), VK_BACK, permit)?;
                        } else {
                            input::hotkey(&["ctrl".into(), "a".into()], permit)?;
                            if text.is_empty() { input::press_in(win::hwnd(*hwnd), VK_DELETE, permit)?; } else { input::type_text(win::hwnd(*hwnd), text, permit)?; }
                        }
                        let uia = &self.uia;
                        Ok(poll(Duration::from_millis(500), || uia.holds(*hwnd, *element, text) || uia.focused_text().is_some_and(|t| uia::same_text(&t, text))))
                    })?
                }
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
            Action::CreateFile { path, text } => files::create_file(path, text, permit)?,
            Action::MovePath { from, to } => files::transfer(from, to, false, permit)?,
            Action::CopyPath { from, to } => files::transfer(from, to, true, permit)?,
            Action::ConvertFile { paths, to } => {
                let paths = if !paths.is_empty() { paths.clone() } else {
                    let ctx = self.context();
                    let w = ctx.foreground().or_else(|| ctx.windows.iter().find(|w| !w.minimized)).context("no window is in front")?;
                    convert::in_front(w.hwnd, &w.title, || if policy::is_browser(&w.app) { self.uia.browser(w.hwnd)?.address } else { None })?
                };
                let (detail, made) = convert::convert(&paths, *to, permit)?;
                permit.check()?;
                if let Err(e) = convert::show(&made) { tracing::warn!("the new file is not shown: {e:#}"); }
                data = serde_json::json!({ "files": made });
                (true, detail)
            }
            Action::DeletePath { path, permanent } => files::delete(path, *permanent, permit)?,
            Action::Record { .. } => bail!("a recording needs to know the private apps"),
        };
        Ok(Outcome { verified, detail, data })
    }

    fn inspect(&self, hwnd: i64) -> Result<Vec<UiElement>> {
        win::ensure_user_window(win::hwnd(hwnd))?;
        self.scene.person_touched(self.person.outside());
        if let Some(known) = self.scene.inspect(hwnd) { return Ok(known); }
        Ok(self.uia.book.tell(hwnd, &self.uia.inspect(hwnd)?))
    }
    fn element_at(&self, x: i32, y: i32) -> Result<Option<UiElement>> { self.uia.at(x, y) }
    fn focused_element(&self) -> Result<Option<UiElement>> { self.uia.focused() }
    fn selected_text(&self) -> Result<Option<String>> { self.uia.selected_text() }
    fn monitors(&self) -> Vec<Monitor> { shot::monitors() }
    fn screenshot(&self, target: ShotTarget, max_edge: u32, excluded: &[String]) -> Result<Screenshot> { self.screenshot_since(target, max_edge, excluded, 0)?.1.ok_or_else(|| anyhow!("no picture")) }
    fn screenshot_since(&self, target: ShotTarget, max_edge: u32, excluded: &[String], last: u64) -> Result<(u64, Option<Screenshot>)> { shot::take(target, max_edge, excluded, guard::secret_places(&self.uia, target, excluded), last) }
    fn record(&self, target: ShotTarget, area: Option<Rect>, seconds: u32, excluded: &[String], permit: &Permit) -> Result<Outcome> {
        let fields = if seconds == 0 { guard::secret_places(&self.uia, target, excluded) } else { vec![] };
        record::keep(target, area, seconds, excluded, fields, permit)
    }
    fn search_field(&self, hwnd: i64, show: bool) -> Option<SearchField> {
        win::ensure_user_window(win::hwnd(hwnd)).ok()?;
        let (id, address, opens) = web::web().search_field(hwnd, show)?;
        if !show { return Some(SearchField { address, opens, ..Default::default() }); }
        let element = std::cell::Cell::new(None);
        // What was just brought into view is told a moment later.
        poll(Duration::from_millis(700), || { let _ = self.inspect(hwnd); element.set(self.uia.book.number_of(hwnd, &id)); element.get().is_some() });
        Some(SearchField { address, element: element.get()?, opens })
    }
    fn tabs(&self) -> Vec<OpenTab> {
        web::web().tabs().into_iter().filter_map(|t| Some(OpenTab { hwnd: t.hwnd?, title: t.title, address: t.address, active: t.active })).collect()
    }
    fn page_text(&self, hwnd: i64) -> Result<String> { win::ensure_user_window(win::hwnd(hwnd))?; web::web().whole(hwnd).map_or_else(|| self.uia.page_text(hwnd), |w| Ok(w.text(false))) }
    fn linked_text(&self, hwnd: i64) -> Option<String> { win::ensure_user_window(win::hwnd(hwnd)).ok()?; Some(web::web().whole(hwnd)?.text(true)) }
    fn links(&self, hwnd: i64) -> Result<Vec<(String, String)>> { win::ensure_user_window(win::hwnd(hwnd))?; web::web().whole(hwnd).map_or_else(|| self.uia.links(hwnd), |w| Ok(w.links())) }
    fn loaded(&self, hwnd: i64) -> Option<u32> { self.scene.loaded(hwnd) }
    fn photo(&self, max_edge: u32, permit: &Permit) -> Result<Screenshot> { camera::take(max_edge, permit) }
    fn changes(&self, since: u64, private: &[String], wait: Duration) -> Result<Changes> { self.scene.person_touched(self.person.outside()); Ok(self.scene.changes(since, private, wait)) }
    fn release_inputs(&self) { input::release_all(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(hwnd: i64, foreground: bool) -> WindowInfo { WindowInfo { hwnd, foreground, ..Default::default() } }

    #[test]
    fn the_country_is_that_of_the_money_unless_it_is_the_default() {
        for (locale, region, is) in [("en-IN", "GB", "IN"), ("hi-Deva-IN", "", "IN"), ("en-US", "DE", "DE"), ("en-US", "US", "US"), ("en", "150", ""), ("", "", "")] { assert_eq!(country_of(locale, region), is, "{locale} {region}"); }
        assert!(matches!(country().len(), 0 | 2));
    }

    #[test]
    fn previous_window_skips_current_and_closed_ones() {
        let open = [w(1, true), w(2, false), w(3, false)];
        assert_eq!(pick_previous(&[1, 9, 3, 2], &open).unwrap().hwnd, 3);
        assert_eq!(pick_previous(&[], &open).unwrap().hwnd, 2);
        // Skyjet in front: 1 is where the user came from, so 3 is the previous one.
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
    fn a_tab_of_the_site_is_known_by_its_title_and_its_address() {
        let (yt, chess) = ("https://www.youtube.com", "https://www.chess.com/");
        for (title, url) in [("(3) lofi - YouTube", yt), ("YouTube", yt), ("(12) YouTube - Audio playing", yt), ("lofi - YouTube - Memory usage - 312 MB", yt), ("Play Chess Online - Chess.com", chess),
            ("Home / X", "https://x.com"), ("Inbox (3) - me@a.com - Gmail", "https://mail.google.com"), ("My Drive - Google Drive", "https://drive.google.com"), ("(2) WhatsApp", "https://web.whatsapp.com"),
            ("Reddit - The heart of the internet", "https://www.reddit.com"), ("Newest Questions - Stack Overflow", "https://stackoverflow.com"), ("Shop online at Amazon.co.uk", "https://www.amazon.co.uk"), ("Google", "https://www.google.com")] { assert!(titled(title, url), "{title}"); }
        for (title, url) in [("youtube - Google Search", yt), ("YouTube - Wikipedia", yt), ("YouTube Music", yt), ("How YouTube works", yt), ("Chess - Lichess", chess), ("cats - Google Search", "https://www.google.com"),
            ("Google", "https://docs.google.com"), ("", yt), ("- -", yt), ("New Tab", "https://localhost")] { assert!(!titled(title, url), "{title}"); }
        assert!(["https://a.com", "https://a.com/", "a.com"].iter().all(|u| front_page(u)));
        assert!(!["https://a.com/b", "https://a.com?q=1", "https://a.com/#x"].iter().any(|u| front_page(u)));
        assert!(on_site("youtube.com/watch?v=1", yt) && !on_site("youtube.com.evil.example", yt) && !on_site("google.com/search?q=youtube", yt));
        assert!(on_site("google.com", "https://www.google.com") && !on_site("google.com/maps", "https://www.google.com"));
    }

    #[test]
    fn a_link_goes_to_the_tab_used_last_that_has_it() {
        let tabs = [("https://www.canva.com/design/2", false), ("https://mail.google.com/mail/u/0/#inbox", false), ("https://www.canva.com/", false), ("https://a.example/x?id=1", false), ("https://canva.com.evil.example/", false), ("https://docs.google.com/document/d/1/edit", true)];
        let pick = |url: &str| pick_tab(tabs.iter().copied(), url);
        assert_eq!((pick("https://www.canva.com"), pick("https://mail.google.com"), pick("http://a.example/x?id=1")), (Some(0), Some(1), Some(3)));
        for url in ["https://www.youtube.com", "https://a.example/x?id=2", "https://a.example/y", "https://www.canva.com#", "https://docs.google.com", "https://docs.google.com/document/d/1/edit"] { assert_eq!(pick(url), None, "{url}"); }
    }

    #[test]
    fn a_search_goes_on_in_a_tab_with_results_of_the_same_site() {
        let pick = |tabs: &[&str], url: &str| pick_tab(tabs.iter().map(|t| (*t, false)), url);
        let (lamp, cats, mail) = ("https://www.amazon.com/s?k=lamp", "https://www.google.com/search?q=cats", "https://mail.google.com/mail/u/0/#search/rent");
        for (now, url) in [("https://www.amazon.in/s?k=shoes&ref=nb_sb", lamp), ("https://www.amazon.in/", lamp), ("https://www.youtube.com/results?search_query=a", "https://www.youtube.com/results?search_query=b"), ("https://www.google.com/search?q=dogs", cats),
            ("https://www.google.com/", cats), ("https://mail.google.com/mail/u/0/#search/bill", mail), ("https://open.spotify.com/search/a", "https://open.spotify.com/search/b")] { assert_eq!(pick(&["https://x.com/home", now], url), Some(1), "{now}"); }
        for (now, url) in [("https://www.amazon.in/Lamp/dp/B01?keywords=shoes", lamp), ("https://www.amazon.in/gp/cart/view.html?k=1", lamp), ("https://www.youtube.com/watch?v=1", "https://www.youtube.com/results?search_query=b"),
            ("https://www.google.com/maps/search/cafe", cats), ("https://mail.google.com/mail/u/0/#inbox", mail), ("https://mail.google.com/mail/u/0/#search/bill/FMfcgz", mail), ("https://docs.google.com/document/d/1/edit?q=a", cats),
            ("https://amazon.evil.example/s?k=a", lamp), ("https://www.amazon.in/s?k=shoes", "https://www.amazon.com/s?k=lamp#"), ("https://www.amazon.in/s?k=shoes", "https://www.amazon.com/dp/B02")] { assert_eq!(pick(&[now], url), None, "{now}"); }
        assert_eq!(pick(&["https://www.amazon.in/dp/1", "https://www.amazon.in/s?k=a", "https://www.amazon.in/s?k=b"], lamp), Some(1), "the one used last");
    }

    #[test]
    fn only_a_new_note_counts_as_empty() {
        assert!(!old_note("Untitled - Notepad"));
        for t in ["*Untitled - Notepad", "todo.txt - Notepad", "*milk, eggs - Notepad", ""] { assert!(old_note(t), "{t}"); }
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
