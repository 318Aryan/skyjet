//! The windows on the desktop.
use crate::{ax::{self, Ax}, points, poll};
use anyhow::{Result, anyhow, bail, ensure};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType, CGRect};
use objc2_core_graphics::{CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowAlpha, kCGWindowBounds, kCGWindowLayer, kCGWindowName, kCGWindowNumber, kCGWindowOwnerPID};
use skyfall_core::{Permit, WindowInfo, WindowOp, lock};
use std::{collections::HashMap, sync::Mutex, time::{Duration, Instant}};

/// A window as the system draws it, front first.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn { pub id: i64, pub pid: i32, pub layer: i64, pub frame: CGRect, pub alpha: f64, /** Only with the permission to see the screen. */ pub title: String }

type Info = CFDictionary<CFString, CFType>;
fn read(i: &Info) -> Option<Drawn> {
    let number = |k: &CFString| i.get(k)?.downcast_ref::<CFNumber>()?.as_i64();
    let bounds = i.get(unsafe { kCGWindowBounds })?;
    let mut frame = CGRect::default();
    unsafe { CGRectMakeWithDictionaryRepresentation(bounds.downcast_ref::<CFDictionary>(), &mut frame) }.then_some(())?;
    Some(Drawn { id: number(unsafe { kCGWindowNumber })?, pid: number(unsafe { kCGWindowOwnerPID })? as i32, layer: number(unsafe { kCGWindowLayer })?, frame,
        alpha: i.get(unsafe { kCGWindowAlpha }).and_then(|a| a.downcast_ref::<CFNumber>()?.as_f64()).unwrap_or(1.0),
        title: i.get(unsafe { kCGWindowName }).and_then(|t| Some(t.downcast_ref::<CFString>()?.to_string())).unwrap_or_default() })
}
fn listed(option: CGWindowListOption, id: u32) -> Vec<Drawn> {
    let Some(all) = CGWindowListCopyWindowInfo(option, id) else { return vec![] };
    // The list is documented to hold dictionaries with these keys.
    let all: CFRetained<objc2_core_foundation::CFArray<Info>> = unsafe { CFRetained::cast_unchecked(all) };
    all.iter().filter_map(|i| read(&i)).collect()
}
/// Everything on the screen, also menus and Skyjet's own windows.
pub fn drawn() -> Vec<Drawn> { listed(CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements, 0) }

/// This window, if it still exists.
pub fn drawn_as(id: i64) -> Option<Drawn> { listed(CGWindowListOption::OptionAll, 0).into_iter().find(|d| d.id == id) }

fn ours() -> i32 { std::process::id() as i32 }

/// The name by which Skyjet's rules know an app: that of its bundle in small letters, and the ones Windows uses for a few that both have.
pub fn app_name(path: &str) -> String {
    let bundle = path.split('/').find_map(|p| p.strip_suffix(".app"));
    let name = bundle.unwrap_or_else(|| path.rsplit('/').next().unwrap_or(path)).to_lowercase();
    match name.as_str() {
        "google chrome" | "google chrome beta" | "google chrome dev" | "google chrome canary" => "chrome", "microsoft edge" => "msedge", "brave browser" => "brave",
        "finder" => "explorer", "system settings" | "system preferences" => "systemsettings", "microsoft teams" => "teams", "microsoft outlook" => "outlook", n => n,
    }.into()
}
pub fn program(pid: u32) -> Option<String> {
    let mut buf = [0u8; 4096];
    let n = unsafe { libc::proc_pidpath(pid as i32, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}
pub fn app_of(pid: i32) -> String { app_name(&program(pid as u32).unwrap_or_default()) }
/// Programs whose big text field is a page to write on.
pub fn editor(app: &str) -> bool { matches!(app, "textedit" | "notes") }

fn same(a: CGRect, b: CGRect) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < 2.0;
    near(a.origin.x, b.origin.x) && near(a.origin.y, b.origin.y) && near(a.size.width, b.size.width) && near(a.size.height, b.size.height)
}
/// The system numbers windows and the Accessibility API names them; both tell only the place. Of several at the same place, both list the front one first.
fn pair(drawn: &[Drawn], windows: Vec<Ax>) -> Vec<(i64, Ax)> {
    let mut left: Vec<&Drawn> = drawn.iter().collect();
    windows.into_iter().filter_map(|w| {
        let f = w.frame()?;
        let i = left.iter().position(|d| same(d.frame, f))?;
        Some((left.remove(i).id, w))
    }).collect()
}

/// The last answer of `list`, and what the system drew then. Asking every app for its windows costs many times more than that.
struct Known { at: Instant, keep: Duration, front: Option<i32>, drawn: Vec<Drawn>, list: Vec<WindowInfo> }
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

/// Windows of apps, front first, without Skyjet's own.
pub fn list() -> Vec<WindowInfo> {
    if ax::allowed().is_err() { return vec![]; }
    let ordinary = |v: Vec<Drawn>| v.into_iter().filter(|d| d.layer == 0 && d.pid != ours() && d.frame.size.width >= 40.0 && d.frame.size.height >= 40.0).collect::<Vec<_>>();
    let all = ordinary(drawn());
    let front = Ax::front_app().map(|a| a.pid()).or(all.first().map(|d| d.pid));
    // Kept while it is read, so that two who ask at once cause one reading.
    let mut known = lock(&KNOWN);
    if let Some(k) = known.as_ref().filter(|k| k.at.elapsed() < k.keep && k.front == front && k.drawn == all) { return k.list.clone(); }
    let at = Instant::now();
    let (mut out, mut hidden) = (vec![], vec![]);
    let (mut seen, mut pids) = (HashMap::new(), vec![]);
    for d in &all { if !pids.contains(&d.pid) { pids.push(d.pid); } }
    let off = ordinary(listed(CGWindowListOption::OptionAll, 0));
    for d in &off { if !pids.contains(&d.pid) { pids.push(d.pid); } }
    for pid in pids {
        let (app, windows) = (app_of(pid), Ax::app(pid).children("AXWindows"));
        let (small, open): (Vec<Ax>, Vec<Ax>) = windows.into_iter().partition(|w| w.is("AXMinimized"));
        let of = |v: &[Drawn]| v.iter().filter(|d| d.pid == pid).cloned().collect::<Vec<_>>();
        let here = of(&all);
        let mut both = pair(&here, open.clone());
        // While a window moves, the two sides tell different places. The only one left over on each side is the same one.
        let (d, mut w) = (here.iter().filter(|d| !both.iter().any(|b| b.0 == d.id)).collect::<Vec<_>>(), open.into_iter().filter(|w| !both.iter().any(|b| b.1 == *w)).collect::<Vec<_>>());
        if let ([d], 1) = (&d[..], w.len()) { both.push((d.id, w.remove(0))); }
        for (id, w) in both { seen.insert(id, (app.clone(), w)); }
        let gone: Vec<Drawn> = of(&off).into_iter().filter(|d| !here.iter().any(|h| h.id == d.id)).collect();
        for (id, w) in pair(&gone, small) { hidden.push(info(id, pid, &app, &w, true)); }
    }
    let focused = front.filter(|p| *p != ours()).and_then(|p| Ax::app(p).child("AXFocusedWindow"));
    for d in &all { if let Some((app, w)) = seen.get(&d.id) { let mut i = info(d.id, d.pid, app, w, false); i.foreground = focused.as_ref() == Some(w); out.push(i); } }
    out.extend(hidden);
    // Not for long if an app is still starting, or if titles can change unseen because the screen may not be captured.
    let sure = all.iter().all(|d| seen.contains_key(&d.id)) && (front == Some(ours()) || out.iter().any(|w| w.foreground)) && all.iter().any(|d| !d.title.is_empty());
    *known = Some(Known { at, keep: Duration::from_millis(if sure { 2000 } else { 200 }), front, drawn: all, list: out.clone() });
    out
}
fn info(id: i64, pid: i32, app: &str, w: &Ax, minimized: bool) -> WindowInfo {
    WindowInfo { hwnd: id, title: w.text("AXTitle").unwrap_or_default(), app: app.into(), pid: pid as u32, rect: w.frame().map(ax::to_rect).unwrap_or_default(), minimized, foreground: false }
}

/// The app in front, also while it is too busy to tell its windows.
pub fn front_app() -> Option<i32> { Ax::front_app().map(|a| a.pid()).or_else(|| drawn().into_iter().find(|d| d.layer == 0 && d.pid != ours()).map(|d| d.pid)) }

/// The number of the window with the keyboard, without the names of all the others.
pub fn foreground() -> Option<i64> {
    let app = Ax::front_app()?;
    let (pid, w) = (app.pid(), app.child("AXFocusedWindow")?);
    if pid == ours() { return None; }
    // While a window moves, the two sides tell different places for a moment.
    (0..10).find_map(|n| {
        if n > 0 { std::thread::sleep(Duration::from_millis(30)); }
        let f = w.frame()?;
        drawn().iter().find(|d| d.pid == pid && d.layer == 0 && same(d.frame, f)).map(|d| d.id)
    })
}

/// The window as the Accessibility API knows it.
pub fn open(id: i64) -> Result<Ax> {
    ax::allowed()?;
    let gone = || anyhow!("that window no longer exists");
    // All, because asking for one number leaves out minimized windows.
    let d = drawn_as(id).ok_or_else(gone)?;
    ensure!(d.pid != ours(), "Skyjet does not operate its own windows; focus the target window first");
    // While a window moves, the two sides tell different places for a moment.
    (0..20).find_map(|n| {
        if n > 0 { std::thread::sleep(Duration::from_millis(50)); }
        let mine: Vec<Drawn> = listed(CGWindowListOption::OptionAll, 0).into_iter().filter(|o| o.pid == d.pid && o.layer == 0).collect();
        pair(&mine, Ax::app(d.pid).children("AXWindows")).into_iter().find(|(i, _)| *i == id).map(|(_, w)| w)
    }).ok_or_else(gone)
}

pub fn focus(id: i64, permit: &Permit) -> Result<bool> {
    let w = open(id)?;
    permit.check()?;
    if w.is("AXMinimized") { w.set_bool("AXMinimized", false)?; } else if foreground() == Some(id) { return Ok(true); }
    let app = Ax::app(w.pid());
    for _ in 0..3 {
        permit.check()?;
        let _ = w.act("AXRaise");
        let _ = app.set_bool("AXFrontmost", true);
        let _ = w.set_bool("AXMain", true);
        if poll(Duration::from_millis(400), || permit.cancelled() || foreground() == Some(id)) { break; }
    }
    permit.check()?;
    Ok(foreground() == Some(id))
}

/// Where a window was before Skyjet made it big.
static BEFORE: Mutex<Vec<(i64, CGRect)>> = Mutex::new(Vec::new());

pub fn operate(op: WindowOp, id: Option<i64>, permit: &Permit) -> Result<(bool, String)> {
    let id = id.or_else(foreground).ok_or_else(|| anyhow!("no window is in front"))?;
    let w = open(id)?;
    let title = w.text("AXTitle").unwrap_or_else(|| app_of(w.pid()));
    let wait = |ok: &dyn Fn() -> bool| poll(Duration::from_millis(1500), || permit.cancelled() || ok());
    permit.check()?;
    Ok(match op {
        WindowOp::Minimize => { w.set_bool("AXMinimized", true)?; (wait(&|| w.is("AXMinimized")), format!("Minimized {title}")) }
        WindowOp::Close => {
            w.child("AXCloseButton").ok_or_else(|| anyhow!("\"{title}\" cannot be closed this way"))?.act("AXPress")?;
            (wait(&|| !drawn().iter().any(|d| d.id == id)), format!("Closed {title}"))
        }
        WindowOp::Restore => {
            if w.is("AXMinimized") { w.set_bool("AXMinimized", false)?; return Ok((wait(&|| !w.is("AXMinimized")), format!("Restored {title}"))); }
            let mut before = lock(&BEFORE);
            let Some(i) = before.iter().position(|b| b.0 == id) else { bail!("\"{title}\" already has its usual size") };
            let (_, r) = before.remove(i);
            w.set_frame(r)?;
            (wait(&|| w.frame().is_some_and(|f| same(f, r))), format!("Restored {title}"))
        }
        WindowOp::Maximize | WindowOp::SnapLeft | WindowOp::SnapRight => {
            if w.is("AXMinimized") { w.set_bool("AXMinimized", false)?; }
            let old = w.frame().ok_or_else(|| anyhow!("the size of \"{title}\" cannot be read"))?;
            let mut r = room(old)?;
            if op != WindowOp::Maximize { r.size.width /= 2.0; }
            if op == WindowOp::SnapRight { r.origin.x += r.size.width; }
            { let mut before = lock(&BEFORE); if !before.iter().any(|b| b.0 == id) { before.push((id, old)); if before.len() > 64 { before.remove(0); } } }
            w.set_frame(r)?;
            // Terminals keep whole lines, so the last few points may be missing.
            let fits = |f: CGRect| (f.origin.x - r.origin.x).abs() < 3.0 && (f.origin.y - r.origin.y).abs() < 3.0 && (f.size.width - r.size.width).abs() < 30.0 && (f.size.height - r.size.height).abs() < 30.0;
            (wait(&|| w.frame().is_some_and(fits)), format!("{} {title}", match op { WindowOp::Maximize => "Maximized", WindowOp::SnapLeft => "Moved to the left half:", _ => "Moved to the right half:" }))
        }
    })
}

/// The part of the screen under this window that is free of the menu bar and the Dock.
fn room(of: CGRect) -> Result<CGRect> {
    crate::on_main(move |mtm| {
        let screens = objc2_app_kit::NSScreen::screens(mtm);
        // AppKit counts from the bottom of the first screen.
        let high = screens.iter().next()?.frame().size.height;
        let flip = |r: CGRect| CGRect { origin: objc2_core_foundation::CGPoint { x: r.origin.x, y: high - r.origin.y - r.size.height }, size: r.size };
        let (x, y) = (of.origin.x + of.size.width / 2.0, of.origin.y + of.size.height / 2.0);
        let inside = |r: CGRect| x >= r.origin.x && x < r.origin.x + r.size.width && y >= r.origin.y && y < r.origin.y + r.size.height;
        screens.iter().find(|s| inside(flip(s.frame()))).or_else(|| screens.iter().next()).map(|s| flip(s.visibleFrame()))
    })?.ok_or_else(|| anyhow!("no screen"))
}

/// The window that a click at this point would reach, looking through Skyjet's drawings, which let the mouse pass.
pub fn at(x: i32, y: i32) -> Result<Drawn> {
    let (px, py, ..) = points(skyfall_core::Rect { x, y, w: 0, h: 0 });
    let id = crate::on_main(move |mtm| {
        let high = objc2_app_kit::NSScreen::screens(mtm).iter().next()?.frame().size.height;
        Some(objc2_app_kit::NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(objc2_foundation::NSPoint { x: px, y: high - py }, 0, mtm) as i64)
    })?;
    let id = id.filter(|i| *i > 0).ok_or_else(|| anyhow!("there is no window at ({x}, {y})"))?;
    let d = listed(CGWindowListOption::OptionIncludingWindow, id as u32).into_iter().next().ok_or_else(|| anyhow!("the window at ({x}, {y}) is gone"))?;
    ensure!(d.pid != ours(), "Skyjet does not operate its own windows");
    Ok(d)
}
/// The app behind a point, and whether Skyjet may use the mouse there: in ordinary windows, and in menus of the app in front.
pub fn usable(d: &Drawn) -> Result<()> {
    if d.layer == 0 { return Ok(()); }
    let app = app_of(d.pid);
    ensure!(app == "windowserver" || Ax::front_app().is_some_and(|a| a.pid() == d.pid), "Skyjet does not click on \"{app}\" there");
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn apps_have_the_names_that_the_rules_know() {
        for (path, name) in [("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "chrome"), ("/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder", "explorer"),
            ("/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal", "terminal"), ("/Applications/iTerm.app/Contents/MacOS/iTerm2", "iterm"), ("/usr/local/bin/alacritty", "alacritty"),
            ("/Applications/Slack.app/Contents/Frameworks/Slack Helper.app/Contents/MacOS/Slack Helper", "slack")] { assert_eq!(app_name(path), name); }
    }
    #[test]
    fn the_screen_lists_windows_without_ours() { assert!(list().iter().all(|w| w.pid != std::process::id())); }
}
