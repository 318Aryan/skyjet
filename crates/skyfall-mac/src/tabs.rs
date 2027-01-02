//! Tabs and pages: through the browser extension where that is connected, else as far as the Accessibility API tells.
use crate::{WinDesktop, apps, ax, input, poll, web, win, write};
use anyhow::{Result, anyhow, bail, ensure};
use serde_json::{Value, json};
use skyfall_core::{address::*, policy::is_browser, *};
use std::time::Duration;

const fn ms(n: u64) -> Duration { Duration::from_millis(n) }
fn key(keys: &[&str], permit: &Permit) -> Result<()> { input::hotkey(&keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>(), permit) }
fn front() -> Option<WindowInfo> { win::list().into_iter().find(|w| w.foreground && is_browser(&w.app)) }
fn address(hwnd: i64) -> Option<String> { ax::page_address(&win::open(hwnd).ok()?) }

impl WinDesktop {
    /// In the tab that shows the site already, or else in a new one of the browser in front.
    pub fn open_url(&self, url: &str, permit: &Permit) -> Result<(bool, String, Value)> {
        let url = valid_url(url)?;
        let done = |(ok, data)| Ok((ok, format!("Opened {url}"), data));
        permit.check()?;
        let front = front();
        if let Some(w) = &front && let Some(now) = address(w.hwnd) {
            let url = own_shop(&now, url);
            if stays(&now, &url) && let Some(ok) = self.type_address(w.hwnd, &url, permit)? { return done((ok, json!({"hwnd": w.hwnd, "opened_in": "same_tab"}))); }
        }
        // A browser that is still starting has no window to tell of, and is meant all the same.
        let seen = front.is_some();
        let pid = front.map(|w| w.pid).or_else(|| win::front_app().filter(|p| is_browser(&win::app_of(*p))).map(|p| p as u32));
        if let Some(b) = pid.map(|p| win::app_of(p as i32)).or_else(apps::browser) {
            if let Some(there) = self.open_tab(url, &b, permit)? { return done(there); }
            if let Some(there) = self.existing_tab(url, &b, permit)? { return done(there); }
        }
        tracing::info!(window = seen, app = ?pid.map(|p| win::app_of(p as i32)), "a web address goes to the browser in front");
        apps::open_url(url, pid, permit)
    }
    pub fn go_on_here(&self, url: &str, permit: &Permit) -> Result<Option<Outcome>> {
        permit.check()?;
        let url = valid_url(url)?;
        let Some((w, now)) = front().and_then(|w| { let now = address(w.hwnd)?; Some((w, now)) }).filter(|(_, now)| !busy(now)) else { return Ok(None) };
        Ok(self.type_address(w.hwnd, &own_shop(&now, url), permit)?.map(|verified| Outcome { verified, detail: format!("Opened {url}"), data: json!({"hwnd": w.hwnd, "opened_in": "same_tab"}) }))
    }

    /// Types into the address bar of the window in front. None if that is not possible.
    fn type_address(&self, h: i64, url: &str, permit: &Permit) -> Result<Option<bool>> {
        let _one = lock(&self.input);
        let hands = permit.takeovers();
        let mine = || win::foreground() == Some(h) && permit.takeovers() == hands;
        if !mine() || key(&["ctrl", "l"], permit).is_err() { permit.check()?; return Ok(None); }
        let give_up = || { tracing::warn!("the address bar was given up: hands still {}, in the address bar {}, as typed {}", mine(), ax::in_address_bar(), ax::focused_text().is_some_and(|t| t.trim() == url)); if mine() && ax::in_address_bar() { for _ in 0..2 { key(&["esc"], permit)?; } } Ok(None) };
        // Typing before the address bar has the keys would write into the page.
        if !poll(ms(2000), || permit.cancelled() || !mine() || ax::in_address_bar()) || !mine() { return give_up(); }
        input::type_text(h, url, permit)?;
        // Takes away what the browser adds from its history.
        key(&["delete"], permit)?;
        if !poll(ms(1500), || permit.cancelled() || !mine() || ax::focused_text().is_some_and(|t| t.trim() == url)) || !ax::in_address_bar() || !mine() { return give_up(); }
        key(&["enter"], permit)?;
        let gone = poll(ms(3000), || permit.cancelled() || !ax::in_address_bar());
        let there = poll(ms(5000), || permit.cancelled() || address(h).is_some_and(|a| host(&a) == host(url)));
        permit.check()?;
        Ok(Some(gone && there && mine()))
    }

    /// The same page or site in another tab, by what the browser extension knows. None without it.
    fn open_tab(&self, url: &str, browser: &str, permit: &Permit) -> Result<Option<(bool, Value)>> {
        let (tabs, front) = (web::web().tabs(), win::foreground());
        let Some(tab) = pick_tab(tabs.iter().filter(|t| t.app() == browser).map(|t| (t.address.as_str(), t.active && t.hwnd.is_some() && t.hwnd == front)), url).and_then(|n| tabs.iter().filter(|t| t.app() == browser).nth(n)) else { return Ok(None) };
        let shown = self.show_tab(tab, &tabs, permit).or_else(|_| { permit.check()?; anyhow::Ok(None) })?;
        if !search_tab(&tab.address, url) { return Ok(shown); }
        // Another search goes on in that tab. Going back still leads to where the user was.
        let Some((true, data)) = shown else { return Ok(None) };
        let Some(hwnd) = data["hwnd"].as_i64() else { return Ok(None) };
        Ok(self.type_address(hwnd, &own_shop(&tab.address, url), permit)?.map(|ok| (ok, data)))
    }
    fn show_tab(&self, tab: &web::Tab, all: &[web::Tab], permit: &Permit) -> Result<Option<(bool, Value)>> {
        let _one = lock(&self.input);
        let front = win::foreground();
        let Some(hwnd) = web::web().go(tab, permit)? else { return Ok(None) };
        // The tab it leaves, for going back; 0 if that is not known.
        let was = (Some(hwnd) == front).then(|| all.iter().find(|t| t.active && t.beside(tab)).map_or(0, |t| t.index + 1));
        Ok(Some((win::focus(hwnd, permit)?, json!({"hwnd": hwnd, "opened_in": "existing_tab", "was": was}))))
    }

    /// The same without the extension: a tab whose title looks like the site. Its address, known once it is shown, decides.
    fn existing_tab(&self, url: &str, browser: &str, permit: &Permit) -> Result<Option<(bool, Value)>> {
        if !front_page(url) { return Ok(None); }
        for w in win::list().into_iter().filter(|w| w.app == browser && !w.minimized) {
            let Ok(window) = win::open(w.hwnd) else { continue };
            let there = || ax::page_address(&window).is_some_and(|a| on_site(&a, url));
            let mut was = None;
            if there() { if w.foreground { return Ok(None); } } else {
                let tabs = ax::tabs(&window);
                let Some(old) = tabs.iter().position(|t| t.active) else { continue };
                let Some(new) = (0..tabs.len()).find(|i| *i != old && titled(&tabs[*i].title, url)) else { continue };
                let _one = lock(&self.input);
                let hands = permit.takeovers();
                permit.check()?;
                let right = tabs[new].e.act("AXPress").is_ok() && poll(ms(1500), || permit.cancelled() || there()) && !permit.cancelled();
                if !right {
                    // After a takeover the tabs are the person's.
                    if permit.takeovers() == hands { let _ = tabs[old].e.act("AXPress"); }
                    permit.check()?;
                    return Ok(None);
                }
                if w.foreground { was = Some(old + 1); }
            }
            return Ok(Some((win::focus(w.hwnd, permit)?, json!({"hwnd": w.hwnd, "opened_in": "existing_tab", "was": was}))));
        }
        Ok(None)
    }

    /// With the title of another of its tabs, that one is meant. Long ones were cut off for the AI.
    pub fn focus(&self, hwnd: i64, title: &str, permit: &Permit) -> Result<(bool, Value)> {
        let window = win::open(hwnd)?;
        if !title.is_empty() && is_browser(&win::app_of(window.pid())) && !window.text("AXTitle").is_some_and(|t| t.starts_with(title)) {
            let meant = |t: &str| title.strip_suffix('…').map_or(t == title, |cut| t.starts_with(cut));
            let tabs = web::web().tabs();
            if let Some(t) = tabs.iter().find(|t| t.hwnd == Some(hwnd) && !t.active && meant(&t.title)) { return self.show_tab(t, &tabs, permit)?.ok_or_else(|| anyhow!("could not tell whether that tab came to the front")); }
            if let Some(t) = ax::tabs(&window).into_iter().find(|t| !t.active && meant(&t.title)) {
                permit.check()?;
                t.e.act("AXPress")?;
                let shown = poll(ms(1500), || permit.cancelled() || ax::tabs(&window).iter().any(|n| n.active && n.title == t.title));
                return Ok((win::focus(hwnd, permit)? && shown, Value::Null));
            }
        }
        Ok((win::focus(hwnd, permit)?, Value::Null))
    }

    /// Those of the extension first. It does not know sleeping tabs and pages from before it was there; of those only the one that is shown tells its address.
    pub fn open_tabs(&self) -> Vec<OpenTab> {
        let mut all: Vec<OpenTab> = web::web().tabs().into_iter().filter_map(|t| Some(OpenTab { hwnd: t.hwnd?, title: t.title, address: t.address, active: t.active })).collect();
        for w in win::list().into_iter().filter(|w| is_browser(&w.app) && !w.minimized) {
            let Ok(window) = win::open(w.hwnd) else { continue };
            let shown = ax::page_address(&window).unwrap_or_default();
            // Browsers add to the title what a tab is doing.
            let new: Vec<_> = ax::tabs(&window).into_iter().filter(|n| !all.iter().any(|t| t.hwnd == w.hwnd && !t.title.is_empty() && n.title.starts_with(&t.title))).collect();
            all.extend(new.into_iter().map(|t| OpenTab { hwnd: w.hwnd, address: if t.active { shown.clone() } else { String::new() }, title: t.title, active: t.active }));
        }
        all
    }

    pub fn whole(&self, hwnd: i64) -> Result<web::Whole> {
        let w = win::open(hwnd)?;
        Ok(web::web().whole(hwnd).unwrap_or_else(|| ax::whole(&w, win::editor(&win::app_of(w.pid())))))
    }

    /// Presses exactly this element of a page with the mouse, because pages trust only such presses. One that would land on anything
    /// else is stopped in the page.
    pub fn press_on_page(&self, hwnd: i64, e: &web::Ref, name: &str, permit: &Permit) -> Result<(bool, String)> {
        ensure!(win::focus(hwnd, permit)?, "could not bring the window of \"{name}\" to the front");
        let at = e.ask("press", name, "")?["point"].take();
        let (Some(x), Some(y)) = (at[0].as_f64(), at[1].as_f64()) else { bail!("something covers \"{name}\"") };
        let (x, y) = web::web().on_screen(hwnd, e, x, y)?;
        ensure!(win::at(x, y)?.id == hwnd, "something covers \"{name}\"");
        // A frame does not know what its page puts over it.
        if e.in_frame() { ensure!(self.element_at(x, y)?.is_some_and(|u| u.name.trim() == name), "something covers \"{name}\""); }
        input::click(x, y, MouseButton::Left, 1, permit)?;
        let hit = e.ask("pressed", name, "").ok().and_then(|r| r["hit"].as_bool());
        ensure!(hit != Some(false), "something else came in the way of \"{name}\", so nothing was pressed; inspect the window again");
        Ok((hit == Some(true), format!("Used \"{name}\"")))
    }

    pub fn fill_on_page(&self, hwnd: i64, e: &web::Ref, name: &str, text: &str, permit: &Permit) -> Result<(bool, String)> {
        permit.check()?;
        let done = |v| Ok((v, format!("Set \"{name}\"")));
        let r = e.ask("text", name, text)?;
        if r["done"] == true { return done(true); }
        // Some editors take only keys.
        ensure!(r["focused"] == true, "\"{name}\" did not accept the keyboard focus");
        ensure!(!text.contains(['\n', '\r', '\t']), "this field only takes typed text, where a line break may send it; click it and use type_text, which asks the user first");
        ensure!(win::focus(hwnd, permit)?, "could not bring the window of \"{name}\" to the front");
        ensure!(!ax::in_address_bar(), "that field did not accept the keyboard focus");
        key(&["ctrl", "a"], permit)?;
        if text.is_empty() { key(&["backspace"], permit)?; } else { write::write(hwnd, text, permit)?; }
        done(poll(ms(500), || e.ask("holds", name, text).is_ok_and(|r| r["done"] == true)))
    }
}
