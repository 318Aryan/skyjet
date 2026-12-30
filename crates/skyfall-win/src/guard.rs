//! Keeps passwords, payments and messages out of video: knows the windows on the screen and what they show, for `skyfall_core::guard`.
//! `look` and `check` go around taking a picture and only compare windows. A thread of its own reads pages, and only while somebody checks.
use crate::{shot, uia::{Book, Signal, Uia}, win};
use skyfall_core::{Rect, ShotTarget, guard::{Calm, Kind, Sight, View, decide, kind, secret_field, to_read}, policy::is_browser};
use std::{
    collections::HashMap,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongW, WS_EX_LAYERED, WS_EX_TRANSPARENT};

const fn ms(n: u64) -> Duration { Duration::from_millis(n) }
/// A change is on the screen a moment before the app reports it.
/// shortcut: a guess; an app that reports later than this can have one frame through, measure it when frames come faster than a few a second.
const LAG: Duration = ms(100);
/// A window that reports nothing is read again after this long, and one that does after the longer time.
const SILENT: Duration = ms(1000);
const RECHECK: Duration = Duration::from_secs(5);
/// A window that cannot be read is tried this often. After that it is blacked out of video for the AI. A recording shows it unless it is a
/// browser: games and other apps that never answer could not be recorded otherwise.
const TRIES: u8 = 10;
/// Nobody has checked for this long: stop reading.
const REST: Duration = Duration::from_secs(2);

struct Page { title: String, kind: Kind, started: Instant, done: Instant, tries: u8 }

#[derive(Default)]
struct State {
    /// By window and process, because both numbers are used again.
    names: HashMap<(i64, u32), String>,
    pages: HashMap<i64, Page>,
    /// What to read: window, app, title, whether it is in front, and for which moment it must be known.
    wanted: Vec<(i64, String, String, bool)>,
    asked: Option<Instant>,
    /// The window whose changes are reported, whether it ever did, and the last time.
    followed: i64,
    speaks: bool,
    changed: Option<Instant>,
    calm: Calm,
    closed: bool,
}
impl State {
    /// Whether what was read of this window holds for a picture taken `at`.
    fn holds(&self, p: &Page, hwnd: i64, at: Instant) -> bool {
        p.started >= at || if self.followed == hwnd && self.speaks { self.changed.is_none_or(|c| c < p.started) && at - p.started < RECHECK } else { at - p.started < SILENT }
    }
}

struct Shared { state: Mutex<State>, news: Condvar, target: ShotTarget, private: Vec<String>, request: Option<String> }
impl Shared { fn lock(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(PoisonError::into_inner) } }

/// One for each video; it stops reading when dropped.
pub struct Guard(Arc<Shared>);
impl Drop for Guard { fn drop(&mut self) { self.0.lock().closed = true; self.0.news.notify_all(); } }

/// What was on the screen around the moment of a picture.
pub struct Look { at: Instant, before: (Rect, Vec<View>), after: Option<(Rect, Vec<View>)> }

impl Guard {
    /// `private`: the user's private and blocked apps. `request`: what the user asked, for video that goes to the AI; `None` for a recording they keep.
    pub fn new(target: ShotTarget, private: Vec<String>, request: Option<String>) -> Self {
        let shared = Arc::new(Shared { state: Mutex::default(), news: Condvar::new(), target, private, request });
        let theirs = shared.clone();
        // Without the thread nothing is ever read, and then no frame passes.
        let _ = std::thread::Builder::new().name("skyfall-guard".into()).spawn(move || keep(&theirs));
        Self(shared)
    }

    /// Call it just before taking the picture.
    pub fn look(&self) -> Look { let before = self.views(); Look { before, at: Instant::now(), after: None } }

    /// Call it right after taking the picture. `Wait`: ask again about the same picture after some 30 ms, or drop it and take a new one.
    /// Parts to black out are places on the desktop. Video for the AI waits at least 100 ms, so that a page that just changed is noticed.
    pub fn check(&self, look: &mut Look) -> Sight {
        if look.after.is_none() { look.after = Some(self.views()); }
        let mut s = self.0.lock();
        s.asked = Some(Instant::now());
        s.wanted.clear();
        let live = self.0.request.as_deref();
        let mut all = Sight::Show;
        for (screen, views) in [Some(&mut look.before), look.after.as_mut()].into_iter().flatten() {
            for v in to_read(views, *screen, &self.0.private) {
                if !s.wanted.iter().any(|w| w.0 == v.hwnd) { s.wanted.push((v.hwnd, v.app.clone(), v.title.clone(), v.front)); }
            }
            for v in &mut *views {
                let Some(p) = s.pages.get(&v.hwnd).filter(|p| p.title == v.title) else { v.kind = Kind::Unread; continue };
                v.kind = if live.is_none() || s.holds(p, v.hwnd, look.at) { p.kind } else { Kind::Unread };
                if p.kind == Kind::Unread && p.tries >= TRIES {
                    // Without a name it counts as private.
                    if live.is_none() && !is_browser(&v.app) { v.kind = Kind::Plain; } else { v.app.clear(); }
                }
            }
            all = match (all, decide(views, *screen, &self.0.private, live)) {
                (Sight::Pause(w), _) | (_, Sight::Pause(w)) => Sight::Pause(w),
                (Sight::Wait, _) | (_, Sight::Wait) => Sight::Wait,
                (Sight::Black(mut a), Sight::Black(b)) => { a.extend(b); Sight::Black(a) }
                (Sight::Show, b) => b,
                (a, Sight::Show) => a,
            };
        }
        self.0.news.notify_all();
        if live.is_some() && look.at.elapsed() < LAG && !matches!(all, Sight::Pause(_)) { all = Sight::Wait; }
        s.calm.settle(look.at, all)
    }

    /// Takes a picture and says what may be shown of it. Gives up with `Wait` after `limit`.
    pub fn frame<T>(&self, limit: Duration, grab: impl FnOnce() -> T) -> (T, Sight) {
        let mut look = self.look();
        let picture = grab();
        loop {
            let sight = self.check(&mut look);
            if sight != Sight::Wait || look.at.elapsed() > limit { return (picture, sight); }
            std::thread::sleep(ms(10));
        }
    }

    fn views(&self) -> (Rect, Vec<View>) { views(self.0.target, &mut self.0.lock().names) }
}

/// Every window that can be seen, also menus and other small ones without a title, front first; and the part of the desktop it is about.
fn views(target: ShotTarget, names: &mut HashMap<(i64, u32), String>) -> (Rect, Vec<View>) {
    let front = win::root(win::foreground());
    let (screen, only) = match target {
        ShotTarget::Monitor { index } => (shot::monitor_rect(index).unwrap_or_default(), None),
        ShotTarget::Window { hwnd } => (win::frame(win::hwnd(hwnd)), Some(win::hwnd(hwnd))),
    };
    let all = match only { Some(h) => vec![h], None => win::top_level() };
    let views = all.into_iter().filter(|h| win::shown(*h) && !win::minimized(*h)).filter_map(|h| {
        let (pid, hwnd) = (win::pid_of(h), win::id(h));
        if only.is_none() && (pid == std::process::id() || matches!(win::class(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")) { return None; }
        let (style, title) = (unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32, win::title(h));
        // A shadow or a frame that other programs draw around their windows.
        if title.is_empty() && style & WS_EX_TRANSPARENT.0 != 0 && style & WS_EX_LAYERED.0 != 0 { return None; }
        let app = names.entry((hwnd, pid)).or_insert_with(|| win::owner(h).1.unwrap_or_default()).clone();
        // A store app that is starting does not have its name yet.
        if app.is_empty() { names.remove(&(hwnd, pid)); }
        Some(View { hwnd, app, title, rect: win::frame(h), front: h == front, solid: style & WS_EX_LAYERED.0 == 0, kind: Kind::Unread })
    }).collect();
    (screen, views)
}

/// Where secrets are entered in what `target` shows, for a single picture. A task may need the rest of a sign-in page, so only these go black.
/// A window that does not answer is shown: many apps never do, and Windows draws passwords as dots anyway.
pub fn secret_places(uia: &Uia, target: ShotTarget, private: &[String]) -> Vec<Rect> {
    let (screen, views) = views(target, &mut HashMap::new());
    to_read(&views, screen, private).into_iter().flat_map(|v| uia.fields(v.hwnd).unwrap_or_default()).filter(secret_field).map(|e| e.rect).collect()
}

fn keep(shared: &Arc<Shared>) {
    // Its own numbers for elements, so that those the AI was told stay as they are.
    let uia = Uia::new(Book::default());
    let mut s = shared.lock();
    while !s.closed {
        let now = Instant::now();
        let rest = s.asked.is_none_or(|t| t.elapsed() > REST);
        // Never more than about a quarter of the time, however restless a page is.
        let due = |p: &Page| p.done + (p.done - p.started) * 3 + if p.kind == Kind::Unread { ms(100) } else { ms(0) };
        let next = s.wanted.iter().filter(|_| !rest).find(|(h, _, title, _)| s.pages.get(h).is_none_or(|p| p.title != *title || due(p) <= now && !(p.kind == Kind::Unread && p.tries >= TRIES && now - p.done < RECHECK) && !s.holds(p, *h, now))).cloned();
        let Some((hwnd, app, title, front)) = next else { s = shared.news.wait_timeout(s, ms(if rest { 1000 } else { 50 })).unwrap_or_else(PoisonError::into_inner).0; continue };
        let tries = s.pages.get(&hwnd).filter(|p| p.title == title && p.kind == Kind::Unread).map_or(0, |p| p.tries);
        let follow = front && s.followed != hwnd;
        if follow { (s.followed, s.speaks, s.changed) = (hwnd, false, None); }
        drop(s);
        if follow {
            let theirs = Arc::downgrade(shared);
            let signal: Signal = Arc::new(move |app| if let Some(shared) = theirs.upgrade() {
                let mut s = shared.lock();
                if s.followed == hwnd { s.changed = Some(Instant::now()); s.speaks |= app; }
            });
            // Without reports it counts as silent and is read more often.
            if let Err(e) = uia.follow(Some((hwnd, signal))) { tracing::debug!("cannot follow the window: {e:#}"); }
        }
        let started = Instant::now();
        let read = uia.glance(hwnd);
        let failed = read.is_err();
        let mut now = kind(&app, &title, read.as_deref().ok());
        // Other apps drawn by Chromium also build their page only after the first question, but some never do.
        if now == Kind::Plain && !is_browser(&app) && tries < TRIES && !title.is_empty() && win::is_chromium(win::hwnd(hwnd)) && !read.is_ok_and(|v| v.iter().any(|e| e.role == "document")) { now = Kind::Unread; }
        s = shared.lock();
        s.pages.insert(hwnd, Page { title, kind: now, started, done: Instant::now(), tries: tries.saturating_add(if failed { 4 } else { 1 }) });
        if s.pages.len() > 200 { let wanted: Vec<i64> = s.wanted.iter().map(|w| w.0).collect(); s.pages.retain(|h, _| wanted.contains(h)); }
    }
    drop(s);
    let _ = uia.follow(None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{Win32::{Foundation::{COLORREF, HWND}, UI::WindowsAndMessaging::*}, core::{PCWSTR, w}};

    /// A window nobody can see or click, with a field for a name and one for a password. Its thread answers for it.
    struct Form { hwnd: i64, stop: std::sync::mpsc::Sender<()>, thread: Option<std::thread::JoinHandle<()>> }
    impl Form {
        fn new() -> Self {
            let ((tx, rx), (stop, stopped)) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
            let thread = std::thread::spawn(move || unsafe {
                let make = |class: PCWSTR, text: PCWSTR, style, y, parent: Option<HWND>, ex| CreateWindowExW(ex, class, text, style, 20, y, 300, if parent.is_some() { 30 } else { 200 }, parent, None, None, None).unwrap();
                let top = make(w!("STATIC"), w!("skyfall-guard"), WS_POPUP, 20, None, WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
                SetLayeredWindowAttributes(top, COLORREF(0), 0, LWA_ALPHA).unwrap();
                let child = WS_CHILD | WS_VISIBLE;
                make(w!("STATIC"), w!("Name"), child, 0, Some(top), WINDOW_EX_STYLE(0));
                make(w!("EDIT"), w!("somebody"), child, 30, Some(top), WINDOW_EX_STYLE(0));
                make(w!("STATIC"), w!("Secret"), child, 70, Some(top), WINDOW_EX_STYLE(0));
                make(w!("EDIT"), w!("hunter2"), child | WINDOW_STYLE(ES_PASSWORD as u32), 100, Some(top), WINDOW_EX_STYLE(0));
                let _ = ShowWindow(top, SW_SHOWNOACTIVATE);
                tx.send(win::id(top)).unwrap();
                while stopped.try_recv().is_err() {
                    let mut m = MSG::default();
                    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); }
                    std::thread::sleep(ms(1));
                }
                let _ = DestroyWindow(top);
            });
            Self { hwnd: rx.recv().unwrap(), stop, thread: Some(thread) }
        }
    }
    impl Drop for Form { fn drop(&mut self) { let _ = self.stop.send(()); let _ = self.thread.take().unwrap().join(); } }

    fn until(what: &str, f: impl Fn() -> bool) { assert!(crate::poll(Duration::from_secs(10), f), "timed out: {what}"); }

    #[test]
    fn a_password_field_is_black_in_a_picture_and_pauses_video() {
        crate::set_dpi_aware();
        let form = Form::new();
        let target = ShotTarget::Window { hwnd: form.hwnd };
        let uia = Uia::new(Book::default());
        until("the password field alone is found", || secret_places(&uia, target, &[]).len() == 1);
        let places = secret_places(&uia, target, &[]);
        let all = win::frame(win::hwnd(form.hwnd));
        assert_eq!((places[0].x - all.x, places[0].y - all.y, places[0].w, places[0].h), (20, 100, 300, 30));
        let dark = |fields| {
            let jpeg = shot::take(target, 2000, &[], fields, 0).unwrap().1.unwrap().jpeg;
            let p = image::load_from_memory(&jpeg).unwrap().to_luma8();
            [45, 115].map(|y| (30..290).filter(|x| p.get_pixel(*x, y).0[0] < 40).count())
        };
        let (before, after) = (dark(vec![]), dark(places));
        assert!(before[1] < 100 && after[1] == 260 && after[0] < 100, "only that field: {before:?} {after:?}");
        assert!(secret_places(&uia, target, &["".into()]).len() == 1);

        for request in [None, Some("help me".to_string())] {
            let g = Guard::new(target, vec![], request);
            assert!(matches!(g.check(&mut g.look()), Sight::Wait), "nothing passes before it was read");
            let (_, sight) = g.frame(Duration::from_secs(5), || ());
            assert_eq!(sight, Sight::Pause("a password field"));
        }
    }

    /// Only counts and times of what is on the screen; nothing that it shows is printed or kept.
    #[test]
    #[ignore = "reads the windows of the person at the computer"]
    fn live_cost() {
        crate::set_dpi_aware();
        let target = ShotTarget::Monitor { index: 0 };
        let g = Guard::new(target, vec![], Some(String::new()));
        let kinds = || { let s = g.0.lock(); let n = |f: fn(&Page) -> bool| s.pages.values().filter(|p| f(p)).count(); (s.wanted.len(), n(|p| p.kind == Kind::Unread), n(|p| matches!(p.kind, Kind::Secret(_))), n(|p| matches!(p.kind, Kind::Chat(_)))) };
        let mut waits = vec![];
        for _ in 0..15 {
            let t = Instant::now();
            let name = match g.frame(Duration::from_secs(3), || ()).1 { Sight::Show => "show", Sight::Black(_) => "black", Sight::Wait => "wait", Sight::Pause(_) => "pause" };
            waits.push((name, t.elapsed().as_millis()));
            std::thread::sleep(ms(300));
        }
        println!("each frame, and ms until it was decided: {waits:?}\nto read, unread, secret, chat: {:?}", kinds());
        let mut one: Vec<f64> = (0..500).map(|_| { let t = Instant::now(); let mut l = g.look(); g.check(&mut l); std::thread::sleep(ms(1)); (t.elapsed() - ms(1)).as_secs_f64() * 1e3 }).collect();
        one.sort_by(f64::total_cmp);
        println!("look and check, with up to a ms of sleeping too long: median {:.2} ms", one[250]);
        let mut one: Vec<f64> = (0..500).map(|_| { let t = Instant::now(); let mut l = g.look(); g.check(&mut l); t.elapsed().as_secs_f64() * 1e3 }).collect();
        one.sort_by(f64::total_cmp);
        println!("look and check: median {:.2} ms, 95 of 100 below {:.2} ms", one[250], one[475]);
        let mut read: Vec<f64> = { let s = g.0.lock(); s.pages.values().map(|p| (p.done - p.started).as_secs_f64() * 1e3).collect() };
        read.sort_by(f64::total_cmp);
        println!("reading a window: {read:.0?} ms");
        let uia = Uia::new(Book::default());
        let times: Vec<u128> = (0..8).map(|_| { let t = Instant::now(); secret_places(&uia, target, &[]); t.elapsed().as_millis() }).collect();
        println!("fields for one picture of the screen: {times:?} ms");
    }
}
