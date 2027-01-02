//! A live picture of the desktop: the windows, and the elements of the one in front.
//! A thread re-reads the front window when it reports a change. It runs only while somebody keeps asking.
use crate::{uia::{Book, Row, Signal, Uia, of_page}, web::web, win};
use skyfall_core::{Changes, UiElement, WindowInfo, lock};
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

const fn ms(n: u64) -> Duration { Duration::from_millis(n) }
/// Nobody has asked for this long: stop following and drop the elements.
const LEASE: Duration = Duration::from_secs(30);
/// Reading waits for this much quiet, but not for more than `RESTLESS` in a window that never stops changing.
const QUIET: Duration = ms(60);
const RESTLESS: Duration = ms(1000);
/// Not every app reports everything, so a window is read again after this long even if it says nothing.
const RECHECK: Duration = Duration::from_secs(5);
/// How old a reading may be when the window has never reported a change, and may just not do so.
const SILENT: Duration = ms(1000);
/// How old it may be while the window goes on changing.
const MOVING: Duration = ms(200);
/// Browsers describe the old place this long after scrolling, measured at up to 650 ms, and never say that it changed.
const LAG: Duration = ms(800);
/// How long a caller waits for a reading before it does without.
const PATIENCE: Duration = ms(2500);
const MAX_GONE: usize = 1000;

struct Item<T> { it: T, born: u64, changed: u64 }

/// Things with an id, and in which version each one appeared, changed or went.
struct Track<T> { items: Vec<Item<T>>, gone: Vec<(u64, i64)>, began: u64 }
impl<T> Track<T> {
    fn new(began: u64) -> Self { Self { items: vec![], gone: vec![], began } }

    /// True if anything differs; everything that does is marked with `version`.
    fn update(&mut self, now: Vec<T>, version: u64, id: impl Fn(&T) -> i64, same: impl Fn(&T, &T) -> bool) -> bool {
        let mut old: std::collections::HashMap<i64, Item<T>> = std::mem::take(&mut self.items).into_iter().map(|i| (id(&i.it), i)).collect();
        let mut differs = false;
        self.items = now.into_iter().map(|it| {
            let (born, changed) = match old.remove(&id(&it)) {
                Some(o) if same(&o.it, &it) => (o.born, o.changed),
                o => { differs = true; (o.map_or(version, |o| o.born), version) }
            };
            Item { it, born, changed }
        }).collect();
        differs |= !old.is_empty();
        self.gone.extend(old.into_keys().map(|i| (version, i)));
        if self.gone.len() > MAX_GONE {
            // Too much to list: whoever knew an earlier version starts over.
            self.gone.clear();
            self.began = version;
            for i in &mut self.items { (i.born, i.changed) = (version, version); }
        }
        differs
    }

    /// Everything that is new, that changed and that went after `since`.
    fn since(&self, since: u64) -> (Vec<&T>, Vec<&T>, Vec<i64>) {
        let some = |new: bool| self.items.iter().filter(|i| i.changed > since && (i.born > since) == new).map(|i| &i.it).collect();
        (some(true), some(false), self.gone.iter().filter(|(v, _)| *v > since && since >= self.began).map(|(_, i)| *i).collect())
    }
}

/// `web`: the browser extension told what is on the page.
struct Front { hwnd: i64, rows: Track<Row>, started: Instant, done: Instant, speaks: bool, web: bool }
impl Front {
    /// How long after an action a reading may still show what was before it. The extension reads the page itself.
    fn lag(&self) -> Duration { if self.web { Duration::ZERO } else { LAG } }
    /// Hardly anything in it: perhaps a browser that is still building its page, which it does without a word. Cheap to read again.
    fn bare(&self) -> bool { self.rows.items.len() < 10 }
}

struct State {
    asked: Option<Instant>,
    /// Apps that must not be read. None until `changes` names them; then only `allowed` is read.
    private: Option<Vec<String>>,
    allowed: i64,
    waiting: u32,
    running: bool,
    version: u64,
    windows: Track<WindowInfo>,
    /// None also while the window in front has not been read yet.
    front: Option<Front>,
    /// When reading it last failed.
    failed: Option<Instant>,
    /// First and last sign of change since the reading began.
    dirty: Option<(Instant, Instant)>,
    /// The page has said that it changed since the reading began. It says so once for many changes, so there is no quiet to wait for.
    news: bool,
    /// When Skyjet last did something itself; what was read before that is out of date.
    touched: Option<Instant>,
    /// When that began, or the person did something: a page younger than this came of it.
    acted: Option<Instant>,
}

struct Shared { state: Mutex<State>, news: Condvar, uia: Uia }

impl Shared {
    /// A web page comes from the extension if that answers, with the frame of the browser around it from Windows. True if so.
    fn read(&self, hwnd: i64) -> anyhow::Result<(Vec<Row>, bool)> {
        let Some(page) = web().read(hwnd) else { return Ok((self.uia.inspect(hwnd)?, false)) };
        let (mut rows, place) = self.uia.frame(hwnd, page.view)?;
        rows.splice(place..place, page.rows.into_iter().map(of_page));
        self.uia.book.number(hwnd, &mut rows);
        Ok((rows, true))
    }
    fn lock(&self) -> MutexGuard<'_, State> { lock(&self.state) }
    fn wait<'a>(&self, s: MutexGuard<'a, State>, limit: Duration) -> MutexGuard<'a, State> { self.news.wait_timeout(s, limit).unwrap_or_else(PoisonError::into_inner).0 }
}

fn is_private(app: &str, private: &[String]) -> bool { app.is_empty() || skyfall_core::listed(app, private) }

/// The window the user means by "this one": the topmost if Skyjet's own bar or the taskbar has the keyboard.
pub(crate) fn front_of(all: &[WindowInfo]) -> Option<&WindowInfo> {
    all.iter().find(|w| w.foreground).or_else(|| all.iter().find(|w| !w.minimized))
}

impl State {
    fn new() -> Self { Self { asked: None, private: None, allowed: 0, waiting: 0, running: false, version: 1, windows: Track::new(1), front: None, failed: None, dirty: None, news: false, touched: None, acted: None } }

    /// The front window, if it may be read.
    fn target(&self, all: &[WindowInfo]) -> Option<i64> {
        front_of(all).filter(|w| match &self.private { Some(p) => !is_private(&w.app, p), None => w.hwnd == self.allowed }).map(|w| w.hwnd)
    }

    fn current(&self, hwnd: i64) -> Option<&Front> {
        self.front.as_ref().filter(|f| f.hwnd == hwnd && self.touched.is_none_or(|t| f.started > t + f.lag() || f.started > t && f.done.elapsed() < ms(100))
            && if self.dirty.is_some() { !(f.web && self.news) && f.done.elapsed() < MOVING } else { f.web || f.speaks && !f.bare() || f.done.elapsed() < SILENT })
    }

    /// When to read next; None if there is no need.
    fn due(&self, now: Instant) -> Option<Instant> {
        let Some(f) = &self.front else { return Some(now) };
        if self.waiting > 0 && self.current(f.hwnd).is_none() { return Some(now); }
        let again = self.touched.map(|t| t + f.lag()).filter(|t| f.started <= *t);
        let changed = match self.dirty { Some(_) if f.web && self.news => Some(now), Some((first, last)) => Some((last + QUIET).min(first + RESTLESS)), None => (f.speaks || f.web).then_some(f.done + if f.bare() { SILENT } else { RECHECK }) };
        // A hair later, so that this reading counts as after the lag.
        let wanted = match (changed, again.map(|t| t + ms(1))) { (Some(a), Some(b)) => a.min(b), (a, b) => a.or(b)? };
        // At most about a tenth of the time goes into reading, however restless the window is.
        Some(wanted.max(f.done + (f.done - f.started) * 9))
    }
}

pub struct Scene(Arc<Shared>);

/// Marks the picture as out of date when an action ends, whatever its result.
pub struct Touched<'a>(&'a Scene);
impl Drop for Touched<'_> {
    fn drop(&mut self) {
        let mut s = self.0.0.lock();
        let now = Instant::now();
        s.touched = Some(now);
        s.dirty = Some((s.dirty.map_or(now, |d| d.0), now));
    }
}

impl Scene {
    pub fn new(book: Book) -> Self {
        Self(Arc::new(Shared { state: Mutex::new(State::new()), news: Condvar::new(), uia: Uia::new(book) }))
    }

    /// An action begins, and ends when the answer is dropped.
    pub fn touch(&self) -> Touched<'_> { self.0.lock().acted = Some(Instant::now()); Touched(self) }

    /// The person used the mouse or keyboard at this moment, so what was read before may be out of date.
    pub fn person_touched(&self, at: Option<Instant>) { let mut s = self.0.lock(); (s.touched, s.acted) = (s.touched.max(at), s.acted.max(at)); }

    /// The number of the page in the front window, if the last action brought it and it has come to rest.
    pub fn loaded(&self, hwnd: i64) -> Option<u32> {
        let since = { let s = self.0.lock(); s.current(hwnd).filter(|f| f.web)?; s.acted? };
        web().loaded(hwnd, since)
    }

    fn ask(&self, s: &mut State) {
        s.asked = Some(Instant::now());
        if !s.running {
            let shared = self.0.clone();
            s.running = std::thread::Builder::new().name("skyfall-scene".into()).spawn(move || keep(&shared)).is_ok();
        }
    }

    /// Waits until the window has been read since it last changed.
    fn settle<'a>(&'a self, mut s: MutexGuard<'a, State>, hwnd: i64) -> MutexGuard<'a, State> {
        let start = Instant::now();
        let end = start + PATIENCE;
        s.waiting += 1;
        self.0.news.notify_all();
        while s.current(hwnd).is_none() && s.failed.is_none_or(|t| t < start) && Instant::now() < end { s = self.0.wait(s, end.saturating_duration_since(Instant::now())); }
        s.waiting -= 1;
        s
    }

    /// The elements of the front window from memory. None for any other window, which has to be read directly.
    pub fn inspect(&self, hwnd: i64) -> Option<Vec<UiElement>> {
        if front_of(&win::list())?.hwnd != hwnd { return None; }
        let mut s = self.0.lock();
        s.allowed = hwnd;
        // The caller may read this one even if it was private when `changes` was last asked.
        if s.front.as_ref().is_none_or(|f| f.hwnd != hwnd) { s.private = None; }
        self.ask(&mut s);
        let s = self.settle(s, hwnd);
        s.current(hwnd).map(|f| self.0.uia.book.tell(hwnd, &f.rows.items.iter().map(|i| i.it.clone()).collect::<Vec<_>>()))
    }

    pub fn changes(&self, since: u64, private: &[String], wait: Duration) -> Changes {
        let end = Instant::now() + wait;
        let mut s = self.0.lock();
        s.private = Some(private.to_vec());
        loop {
            self.ask(&mut s);
            let mut all = win::list();
            // Before leaving out the private ones, or the window behind a private one would pass for the front one.
            let target = s.target(&all);
            all.retain(|w| !is_private(&w.app, private));
            let version = s.version + 1;
            if s.windows.update(all, version, |w| w.hwnd, |a, b| a == b) { s.version = version; }
            if let Some(h) = target { s = self.settle(s, h); }
            if s.version > since || Instant::now() >= end { return self.report(&s, since, target); }
            // Windows are looked at again now and then; elements announce themselves.
            s = self.0.wait(s, ms(50).min(end.saturating_duration_since(Instant::now())));
        }
    }

    fn report(&self, s: &State, since: u64, target: Option<i64>) -> Changes {
        let (new, changed, closed) = s.windows.since(since);
        let mut c = Changes { version: s.version, windows: new.into_iter().chain(changed).cloned().collect(), closed, front: target, ..Default::default() };
        // Too slow to be up to date is still better than nothing; actions check each element again.
        let Some(f) = s.front.as_ref().filter(|f| Some(f.hwnd) == target) else { return c };
        let rows: Vec<Row> = f.rows.items.iter().map(|i| i.it.clone()).collect();
        c.elements = self.0.uia.book.tell(f.hwnd, &rows);
        c.fresh = since < f.rows.began;
        let (added, changed, removed) = f.rows.since(since);
        let plain = |v: Vec<&Row>| v.into_iter().map(|r| r.0.clone()).collect();
        (c.added, c.changed, c.removed) = (plain(added), plain(changed), removed.into_iter().map(|i| i as u32).collect());
        c
    }
}

/// Position is left out: it says nothing new, and scrolling would report everything.
fn same_row(a: &Row, b: &Row) -> bool {
    let k = |r: &Row| (r.0.enabled, r.0.focused);
    k(a) == k(b) && a.0.name == b.0.name && a.0.value == b.0.value && a.0.role == b.0.role
}

fn keep(shared: &Arc<Shared>) {
    let mut following = None;
    let mut s = shared.lock();
    loop {
        if s.asked.is_none_or(|t| t.elapsed() > LEASE) {
            if following.is_none() { s.running = false; return; }
            (following, s.front) = (None, None);
            drop(s);
            web().follow(None);
            let _ = shared.uia.follow(None);
            s = shared.lock();
            // Somebody may have asked again meanwhile.
            continue;
        }
        drop(s);
        let all = win::list();
        s = shared.lock();
        let target = s.target(&all);
        if target != following {
            following = target;
            (s.front, s.dirty, s.news) = (None, None, false);
            drop(s);
            let theirs = Arc::downgrade(shared);
            web().follow(target.map(|h| { let theirs = theirs.clone(); (h, Box::new(move || {
                let Some(shared) = theirs.upgrade() else { return };
                let mut s = shared.lock();
                let now = Instant::now();
                (s.dirty, s.news) = (Some((s.dirty.map_or(now, |d| d.0), now)), true);
                shared.news.notify_all();
            }) as _) }));
            let signal = move |hwnd: i64| -> Signal { Arc::new(move |app| {
                let Some(shared) = theirs.upgrade() else { return };
                let mut s = shared.lock();
                let now = Instant::now();
                if let Some(f) = s.front.as_mut().filter(|f| f.hwnd == hwnd) { f.speaks |= app; }
                s.dirty = Some((s.dirty.map_or(now, |d| d.0), now));
                shared.news.notify_all();
            }) };
            // Without events the window is simply read again when somebody asks.
            if let Err(e) = shared.uia.follow(target.map(|h| (h, signal(h)))) { tracing::debug!("cannot follow the window: {e:#}"); }
            s = shared.lock();
        }
        let now = Instant::now();
        let due = following.and_then(|h| Some((h, s.due(now)?)));
        if let Some((h, _)) = due.filter(|d| d.1 <= now) {
            (s.dirty, s.news) = (None, false);
            drop(s);
            let rows = shared.read(h);
            s = shared.lock();
            match rows {
                Ok((rows, web)) => {
                    let version = s.version + 1;
                    let (mut track, speaks) = match s.front.take() { Some(f) => (f.rows, f.speaks), None => (Track::new(version), false) };
                    if track.update(rows, version, |r| r.0.id.into(), same_row) { s.version = version; }
                    s.front = Some(Front { hwnd: h, rows: track, started: now, done: Instant::now(), speaks, web });
                    shared.news.notify_all();
                }
                Err(e) => {
                    tracing::debug!("cannot read the window: {e:#}");
                    s.failed = Some(Instant::now());
                    shared.news.notify_all();
                    s = shared.wait(s, ms(500));
                }
            }
            continue;
        }
        // The front window is looked up ten times a second, which costs less than a hook that hears of every window.
        s = shared.wait(s, due.map_or(ms(100), |d| d.1 - now).min(ms(100)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(v: &[(i64, &'static str)]) -> Vec<(i64, &'static str)> { v.to_vec() }

    #[test]
    fn a_track_reports_exactly_what_changed_since_a_version() {
        let mut t = Track::new(1);
        let put = |t: &mut Track<_>, v, now| t.update(now, v, |x: &(i64, &str)| x.0, |a, b| a == b);
        assert!(put(&mut t, 1, list(&[(1, "a"), (2, "b"), (3, "c")])));
        assert!(!put(&mut t, 2, list(&[(3, "c"), (1, "a"), (2, "b")])), "order alone is no change");
        assert!(put(&mut t, 2, list(&[(1, "a"), (2, "B"), (4, "d")])));
        assert!(put(&mut t, 3, list(&[(1, "a"), (2, "B"), (4, "D")])));
        assert_eq!(t.since(0), (vec![&(1, "a"), &(2, "B"), &(4, "D")], vec![], vec![]));
        assert_eq!(t.since(1), (vec![&(4, "D")], vec![&(2, "B")], vec![3]));
        assert_eq!(t.since(2), (vec![], vec![&(4, "D")], vec![]));
        assert_eq!(t.since(3), (vec![], vec![], vec![]));
        assert!(put(&mut t, 4, (100..1200).map(|i| (i, "x")).collect()) && put(&mut t, 5, list(&[(7, "z")])));
        assert_eq!((t.began, t.since(4)), (5, (vec![&(7, "z")], vec![], vec![])), "too many to list");
    }

    #[test]
    fn a_window_is_read_at_once_when_unread_or_asked_for_and_otherwise_rarely() {
        let mut s = State::new();
        let now = Instant::now();
        assert_eq!(s.due(now), Some(now), "never read: due now, not a moment later");
        s.front = Some(Front { hwnd: 1, rows: Track::new(2), started: now - ms(20), done: now - ms(10), speaks: false, web: false });
        assert!(s.due(now).is_none() && s.current(1).is_some(), "still, and just read");
        s.touched = Some(now);
        s.dirty = Some((now, now));
        assert!(s.current(1).is_none() && s.due(now).unwrap() == now + ms(80), "nobody waits, so at most a tenth of the time");
        s.waiting = 1;
        assert_eq!(s.due(now), Some(now));
        // After the lag it is read once more, asked for or not, and only then trusted for longer.
        (s.waiting, s.dirty) = (0, None);
        s.touched = Some(now - ms(30));
        assert!(s.current(1).is_some() && s.due(now) == Some(now + ms(771)));
        s.front.as_mut().unwrap().done = now - ms(150);
        s.front.as_mut().unwrap().started = now - ms(20);
        assert!(s.current(1).is_none(), "may still show the place from before scrolling");
        s.touched = Some(now - LAG - ms(30));
        assert!(s.current(1).is_some() && s.due(now).is_none());
        // A nearly empty window that sends events is still read again soon.
        s.front.as_mut().unwrap().speaks = true;
        assert_eq!(s.due(now), Some(now - ms(150) + SILENT));
        // The extension reads the page as it is, so there is nothing to wait for after an action.
        let f = s.front.as_mut().unwrap();
        (f.web, f.started, f.done) = (true, now - ms(5), now - ms(4));
        s.touched = Some(now - ms(6));
        assert!(s.current(1).is_some());
        (s.dirty, s.news) = (Some((now, now)), true);
        assert!(s.current(1).is_none() && s.due(now) == Some(now + ms(5)), "told of a change");
    }

    #[test]
    fn private_and_unknown_apps_are_left_out() {
        let p = ["keepassxc".to_string()];
        assert!(is_private("KeePassXC", &p) && is_private("", &p) && !is_private("notepad", &p));
    }
}
