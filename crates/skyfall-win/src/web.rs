//! The page in front, as the browser extension in `extension/` tells it: at once, where Windows says it 0.6 s later.
//!
//! The browser starts this same program once more (`host`), which passes messages between the extension and a pipe of the running
//! Skyjet. Only this Windows account may open the pipe, and both ends make sure that the other one is this very program; the
//! browser lets nothing but the extension talk to the host. No port is open, so no web page can reach it.
use crate::{apps, uia::{MAX_ELEMENTS, Row, Seen, Thing}, win};
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use skyfall_core::{Gate, Permit, Rect, UiElement, lock};
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, atomic::{AtomicU64, Ordering::SeqCst}, mpsc::{Sender, channel}},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions}, sync::mpsc::{UnboundedSender, unbounded_channel}};
use windows::Win32::{
    Foundation::{HANDLE, HLOCAL, LocalFree},
    Security::{Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1}, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES},
    System::{Diagnostics::ToolHelp::*, Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId}, Registry::*},
};
use windows::core::HSTRING;

/// The extension's ids, and the only ones that may talk to Skyjet. The first follows from the `key` in the manifest, wherever the
/// folder is loaded from. Each store gives an id of its own at the first upload: ADD IT HERE, nowhere else (store/STEPS.md).
const IDS: &[&str] = &["kbooepfinfbmojnccpacpbeidabipdhe"];
const HOST: &str = "app.skyfall.browser";
/// Edge, Brave and Vivaldi look here as well.
const KEY: &str = r"Software\Google\Chrome\NativeMessagingHosts\app.skyfall.browser";
const ICONS: [(&str, &[u8]); 2] = [("icon32.png", include_bytes!("../../../extension/icon32.png")), ("icon128.png", include_bytes!("../../../extension/icon128.png"))];
const FILES: [(&str, &str); 3] = [("manifest.json", include_str!("../../../extension/manifest.json")), ("background.js", include_str!("../../../extension/background.js")), ("page.js", include_str!("../../../extension/page.js"))];
/// Browsers of Chromium, whose extensions these are.
const BROWSERS: &[&str] = &["chrome", "msedge", "brave", "vivaldi", "opera", "chromium"];
const MAX_MESSAGE: usize = 8 << 20;
/// A page that has not answered by then is read the other way, and not asked again for `SULK`.
const PATIENCE: Duration = Duration::from_millis(300);
const SULK: Duration = Duration::from_secs(2);
/// For a whole page with its frames, of which there are at most `FRAMES`.
const WHOLE: Duration = Duration::from_millis(1500);
const FRAMES: usize = 10;

/// What a page says of itself. It comes from the extension, but every name in it was written by the page.
#[derive(Deserialize)]
struct Page { doc: u32, n: u64, path: Option<Vec<u32>>, url: String, title: String, w: f64, h: f64, dpr: f64, zoom: f64, more: bool, items: Vec<Item> }
/// Id, depth, role, name, value, x, y, width, height, and 1 enabled + 2 focused + 4 password.
#[derive(Deserialize)]
struct Item(u32, u32, String, String, String, f64, f64, f64, f64, u8);

/// The tab in front: its page and the frames in it, by the browser's number for each.
#[derive(Default)]
struct Pages { tab: i64, frames: HashMap<i64, Page> }
impl Pages {
    /// Pages overtaken by a newer reading are dropped. True if it was news.
    fn put(&mut self, tab: i64, frame: i64, page: Page) -> bool {
        if self.tab != tab { *self = Self { tab, ..Default::default() }; }
        if self.frames.get(&frame).is_some_and(|old| old.doc == page.doc && old.n >= page.n) { return false; }
        // A new page has frames of its own.
        if frame == 0 && self.frames.get(&0).is_some_and(|old| old.doc != page.doc) { self.frames.clear(); }
        self.frames.retain(|f, p| *f == frame || p.path != page.path);
        self.frames.insert(frame, page);
        true
    }
    fn child(&self, path: &[u32], index: u32) -> Option<(i64, &Page)> {
        self.frames.iter().find(|(_, p)| p.path.as_deref().is_some_and(|p| p.split_last() == Some((&index, path)))).map(|(f, p)| (*f, p))
    }
}

struct Conn { browser: u32, app: String, out: UnboundedSender<Value>, next: AtomicU64, waiting: Mutex<HashMap<u64, Sender<Value>>>, pages: Mutex<Pages>, sulking: Mutex<Option<Instant>> }


impl Conn {
    fn ask(&self, mut q: Value, limit: Duration) -> Result<Value> {
        let (tx, rx) = channel();
        let id = self.next.fetch_add(1, SeqCst);
        q["id"] = json!(id);
        lock(&self.waiting).insert(id, tx);
        let answer = self.out.send(q).map_err(|_| anyhow!("the browser is gone")).and_then(|()| rx.recv_timeout(limit).context("the page did not answer"));
        lock(&self.waiting).remove(&id);
        answer
    }

    /// Reads the page anew.
    fn look(&self) -> Option<()> {
        if lock(&self.sulking).is_some_and(|t| t.elapsed() < SULK) { return None; }
        let answer = self.ask(json!({"op": "look"}), PATIENCE);
        *lock(&self.sulking) = answer.is_err().then(Instant::now);
        self.keep(answer.ok()?).map(|_| ())
    }

    /// Adds all of one frame and of those in it. A frame inside that does not answer is left out.
    fn tell_whole(&self, frame: i64, end: Instant, asked: &mut usize, all: &mut Vec<Piece>) -> Option<()> {
        *asked += 1;
        let (tab, doc) = { let pages = lock(&self.pages); (pages.tab, pages.frames.get(&frame)?.doc) };
        let limit = end.saturating_duration_since(Instant::now());
        let by = (SystemTime::now().duration_since(UNIX_EPOCH).ok()? + limit).as_millis() as u64;
        let mut r = self.ask(json!({"op": "whole", "tab": tab, "frame": frame, "doc": doc, "by": by}), limit).ok()?;
        for p in serde_json::from_value::<Vec<Piece>>(r["whole"].take()).ok()? {
            let Piece::Frame { frame: i } = p else { all.push(p); continue };
            let child = { let pages = lock(&self.pages); pages.frames.get(&frame).and_then(|p| pages.child(p.path.as_deref()?, i)).map(|c| c.0) };
            if let Some(f) = child && *asked < FRAMES { self.tell_whole(f, end, asked, all); }
        }
        Some(())
    }

    fn keep(&self, mut m: Value) -> Option<bool> {
        let (tab, frame) = (m["tab"].as_i64()?, m["frame"].as_i64()?);
        let page = serde_json::from_value(m["page"].take()).map_err(|e| tracing::debug!("a page that cannot be read: {e}")).ok()?;
        Some(lock(&self.pages).put(tab, frame, page))
    }
}

/// When an answer comes too late, so that it must not act behind the caller's back.
fn by(limit: Duration) -> u64 { (SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default() + limit).as_millis() as u64 }

/// A tab as its page names itself. Private and sleeping ones are not among them, nor are the browser's own pages.
#[derive(Clone)]
pub struct Tab { conn: Arc<Conn>, id: i64, window: i64, pub index: u64, pub active: bool, used: f64, pub address: String, pub title: String, /** None if the window shows a page that does not name itself. */ pub hwnd: Option<i64> }
impl Tab {
    pub fn app(&self) -> &str { &self.conn.app }
    pub fn beside(&self, other: &Tab) -> bool { Arc::ptr_eq(&self.conn, &other.conn) && self.window == other.window }
}

/// A piece of a whole page, in the order in which it reads. A link comes after its words.
#[derive(Deserialize)]
#[serde(untagged)]
enum Piece { Text(String), Link { link: String, to: String }, Field { field: String, value: String, secret: bool }, Frame { frame: u32 } }
/// Everything a page says, with its frames, wherever it is scrolled to.
pub struct Whole(Vec<Piece>);
impl Whole {
    /// One line for each row of a table and entry of a list. `links`: with the address behind each link, in every line only once.
    pub fn text(&self, links: bool) -> String {
        let (mut out, mut told) = (String::new(), HashSet::new());
        for p in &self.0 {
            match p {
                Piece::Text(t) => { if t.contains('\n') { told.clear(); } out += t; }
                Piece::Link { to, .. } => if links && to.len() < 400 && told.insert(to) { out += &format!(" <{to}>"); },
                Piece::Field { field, value, secret } => {
                    // Card numbers and codes, as in pictures.
                    let hide = skyfall_core::guard::secret_field(&UiElement { role: "edit".into(), name: field.clone(), is_password: *secret, ..Default::default() });
                    out += &format!("[{field}: {}]", if hide { "(hidden)" } else { value });
                }
                Piece::Frame { .. } => {}
            }
        }
        out
    }
    /// Name and address of every link.
    pub fn links(self) -> Vec<(String, String)> { self.0.into_iter().filter_map(|p| match p { Piece::Link { link, to } => Some((link, to)), _ => None }).collect() }
}

/// One element of a page, for doing something with exactly that one.
#[derive(Clone)]
pub struct Ref { conn: Arc<Conn>, tab: i64, frame: i64, doc: u32, el: u32 }
impl Ref {
    /// `name` is what it was called when it was judged; the page refuses if that has changed.
    pub fn ask(&self, op: &str, name: &str, text: &str) -> Result<Value> {
        let limit = Duration::from_millis(1500);
        // An answer that comes too late must not act behind the caller's back.
        let by = (SystemTime::now().duration_since(UNIX_EPOCH)? + limit).as_millis() as u64;
        let r = self.conn.ask(json!({"op": op, "tab": self.tab, "frame": self.frame, "doc": self.doc, "el": self.el, "name": name, "text": text, "by": by}), limit)?;
        ensure!(r["gone"].is_null(), "the page of \"{name}\" is gone; inspect the window again");
        if let Some(why) = r["error"].as_str() { bail!("\"{name}\" was not used: {why}; inspect the window again"); }
        Ok(r)
    }
    pub fn in_frame(&self) -> bool { self.frame != 0 }
}

/// How a point in a frame becomes one on the screen.
#[derive(Clone, Copy)]
struct Spot { x: f64, y: f64, scale: f64 }
impl Spot {
    fn at(&self, x: f64, y: f64) -> (i32, i32) { ((self.x + x * self.scale).round() as i32, (self.y + y * self.scale).round() as i32) }
}

/// The whole page as rows, frames in their places. `make` ties a row to its frame and element.
struct Layout<'a> { pages: &'a Pages, make: &'a dyn Fn(i64, u32, u32, &str) -> Seen, rows: Vec<Row>, spots: HashMap<i64, Spot> }
impl Layout<'_> {
    fn lay(&mut self, frame: i64, page: &Page, spot: Spot, clip: Rect, depth: u32) {
        const ROLES: &[&str] = &["button", "hyperlink", "checkbox", "menuitem", "radiobutton", "edit", "combobox", "listitem", "list", "tabitem", "treeitem", "slider", "spinner", "dataitem", "text", "image", "group"];
        if self.spots.insert(frame, spot).is_some() { return; }
        let whole = UiElement { depth: depth.min(255) as u8, role: "document".into(), name: page.title.clone(), value: Some(format!("{}{}", page.url, if page.more { skyfall_core::MORE_BELOW } else { "" })), rect: clip, enabled: true, ..Default::default() };
        self.rows.push((whole, Arc::new((self.make)(frame, page.doc, 0, &page.title))));
        for Item(el, d, role, name, value, x, y, w, h, flags) in &page.items {
            if self.rows.len() >= MAX_ELEMENTS { return; }
            let ((left, top), (right, bottom)) = (spot.at(*x, *y), spot.at(x + w, y + h));
            let (left, top, right, bottom) = (left.max(clip.x), top.max(clip.y), right.min(clip.x + clip.w), bottom.min(clip.y + clip.h));
            if right <= left || bottom <= top { continue; }
            let rect = Rect { x: left, y: top, w: right - left, h: bottom - top };
            if role == "frame" {
                let Some((f, child)) = name.parse().ok().and_then(|i| self.pages.child(page.path.as_deref()?, i)).filter(|(_, c)| c.w > 0.0) else { continue };
                // A frame may be drawn larger or smaller than it is.
                self.lay(f, child, Spot { x: spot.x + x * spot.scale, y: spot.y + y * spot.scale, scale: spot.scale * w / child.w }, rect, depth.saturating_add(*d));
            } else if ROLES.contains(&role.as_str()) {
                let is_password = flags & 4 != 0;
                let mut e = UiElement { id: 0, depth: depth.saturating_add(*d).min(255) as u8, role: role.clone(), name: name.clone(), value: Some(value.clone()).filter(|v| !v.is_empty() && !is_password), rect, enabled: flags & 1 != 0, focused: flags & 2 != 0, is_password };
                // Card numbers and codes, as in pictures.
                if skyfall_core::guard::secret_field(&e) { e.value = None; }
                self.rows.push((e, Arc::new((self.make)(frame, page.doc, *el, name))));
            }
        }
    }
}

/// The window's title begins with the page's, and says nothing of a private window: the extension is not told of those, and
/// would describe the normal window behind.
fn titled(window: &str, page: &str) -> bool {
    let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let (window, page) = (squash(window), squash(page).chars().take(200).collect::<String>());
    let Some(rest) = (!page.is_empty()).then(|| window.strip_prefix(&page)).flatten() else { return false };
    page.chars().count() == 200 && !window.contains(" - ") || !rest.contains(['(', '[']) && !rest.to_lowercase().contains("inprivate")
}

/// The part of a browser window that shows the page.
fn view(hwnd: i64, w: f64, h: f64) -> Option<Rect> {
    win::children(win::hwnd(hwnd)).into_iter().filter(|c| win::class(*c) == "Chrome_RenderWidgetHostHWND" && win::shown(*c)).map(win::raw_rect)
        .find(|r| (f64::from(r.w) - w).abs() <= 2.0 && (f64::from(r.h) - h).abs() <= 2.0)
}

type News = Box<dyn Fn() + Send + Sync>;
#[derive(Default)]
pub struct Web { conns: Mutex<Vec<Arc<Conn>>>, listener: Mutex<Option<(u32, News)>> }
/// What was read, and where the page is.
pub struct Front { pub rows: Vec<Row>, pub view: Rect, conn: Arc<Conn>, spots: HashMap<i64, Spot> }

impl Web {
    fn conn(&self, hwnd: i64) -> Option<Arc<Conn>> {
        let pid = win::pid_of(win::hwnd(hwnd));
        lock(&self.conns).iter().rev().find(|c| c.browser == pid).cloned()
    }
    /// Browsers whose extension is connected.
    pub fn browsers(&self) -> Vec<String> { lock(&self.conns).iter().map(|c| c.app.clone()).collect() }

    /// The page in this window as it is now. None without the extension, for pages it may not read, and when it does not answer.
    pub fn read(&self, hwnd: i64) -> Option<Front> {
        let conn = self.conn(hwnd)?;
        conn.look()?;
        let pages = lock(&conn.pages);
        let page = pages.frames.get(&0)?;
        // Fingers can enlarge a page beyond its window; that is rare, and positions would be wrong.
        if page.zoom != 1.0 || !titled(&win::title(win::hwnd(hwnd)), &page.title) { return None; }
        let view = view(hwnd, page.w * page.dpr, page.h * page.dpr)?;
        let make = |frame, doc, el, name: &str| Seen { thing: Thing::Web(Ref { conn: conn.clone(), tab: pages.tab, frame, doc, el }), runtime_id: vec![-9, doc as i32, el as i32], name: name.into() };
        let mut all = Layout { pages: &pages, make: &make, rows: vec![], spots: HashMap::new() };
        all.lay(0, page, Spot { x: view.x.into(), y: view.y.into(), scale: page.dpr }, view, 0);
        let Layout { rows, spots, .. } = all;
        drop(pages);
        Some(Front { rows, view, conn, spots })
    }

    /// The search field of the site, or the button that brings it out: its identity, the page's address, and whether it is the button.
    pub fn search_field(&self, hwnd: i64, show: bool) -> Option<(Vec<i32>, String, bool)> {
        let front = self.read(hwnd)?;
        let (tab, limit) = (lock(&front.conn.pages).tab, Duration::from_millis(700));
        let r = front.conn.ask(json!({"op": "searcher", "tab": tab, "frame": 0, "show": show, "by": by(limit)}), limit).ok()?;
        Some((vec![-9, r["doc"].as_i64()? as i32, r["el"].as_i64()? as i32], r["url"].as_str()?.to_owned(), r["opens"] == true))
    }

    /// All tabs of the browsers with the extension, used last first.
    pub fn tabs(&self) -> Vec<Tab> {
        let conns = lock(&self.conns).clone();
        let windows = if conns.is_empty() { return vec![] } else { win::list() };
        let mut all = vec![];
        for conn in conns {
            let Ok(r) = conn.ask(json!({"op": "tabs"}), Duration::from_millis(500)) else { continue };
            let text = |t: &Value, k: &str| t[k].as_str().unwrap_or_default().to_owned();
            let told: Vec<Tab> = r["tabs"].as_array().into_iter().flatten().filter_map(|t| Some(Tab { conn: conn.clone(), id: t["tab"].as_i64()?, window: t["window"].as_i64()?, index: t["index"].as_u64()?, active: t["active"] == true,
                used: t["used"].as_f64().unwrap_or_default(), address: text(t, "url"), title: text(t, "title"), hwnd: None })).collect();
            let mine: Vec<_> = windows.iter().filter(|w| w.pid == conn.browser).collect();
            let hwnds: Vec<Option<i64>> = told.iter().map(|t| {
                let shown = told.iter().find(|a| a.active && a.window == t.window);
                let mut fit = mine.iter().filter(|w| shown.is_some_and(|a| titled(&w.title, &a.title)));
                fit.next().filter(|_| fit.next().is_none()).or_else(|| mine.first().filter(|_| mine.len() == 1)).map(|w| w.hwnd)
            }).collect();
            all.extend(told.into_iter().zip(hwnds).map(|(t, hwnd)| Tab { hwnd, ..t }));
        }
        all.sort_by(|a, b| b.used.total_cmp(&a.used));
        all
    }

    /// Shows a tab, unless it has another page by now, and finds its window. None if that cannot be told.
    pub fn go(&self, tab: &Tab, permit: &Permit) -> Result<Option<i64>> {
        permit.check()?;
        let limit = Duration::from_secs(1);
        let r = tab.conn.ask(json!({"op": "go", "tab": tab.id, "url": tab.address, "by": by(limit)}), limit)?;
        let Some(title) = r["title"].as_str() else { bail!("that tab is gone or shows something else by now") };
        let found = std::cell::Cell::new(None);
        crate::poll(limit, || {
            let all: Vec<_> = win::list().into_iter().filter(|w| w.pid == tab.conn.browser && titled(&w.title, title)).collect();
            found.set(all.iter().find(|w| Some(w.hwnd) == tab.hwnd).or_else(|| all.iter().find(|w| w.foreground)).or_else(|| all.first().filter(|_| all.len() == 1)).map(|w| w.hwnd));
            found.get().is_some() || permit.cancelled()
        });
        Ok(found.get())
    }

    /// Everything the page in this window says. None when Windows has to tell it, as for `read`, and when it takes too long.
    pub fn whole(&self, hwnd: i64) -> Option<Whole> {
        let conn = self.read(hwnd)?.conn;
        let (mut all, mut asked, end) = (vec![], 0, Instant::now() + WHOLE);
        conn.tell_whole(0, end, &mut asked, &mut all)?;
        let all = Whole(all);
        // A document shown by the browser itself, or one that is only drawn.
        (!all.text(false).trim().is_empty()).then_some(all)
    }

    /// The number of the page in this window, if it began after `since` and is there completely.
    pub fn loaded(&self, hwnd: i64, since: Instant) -> Option<u32> {
        let conn = self.conn(hwnd)?;
        let (tab, now) = (lock(&conn.pages).tab, Instant::now());
        let r = conn.ask(json!({"op": "loaded", "tab": tab, "frame": 0}), PATIENCE).ok()?;
        let began = now.checked_sub(Duration::try_from_secs_f64(r["age"].as_f64()? / 1e3).ok()?)?;
        (r["loaded"] == true && began > since).then(|| r["doc"].as_u64().map(|d| d as u32))?
    }

    /// Where a point of an element's page is on the screen now.
    pub fn on_screen(&self, hwnd: i64, r: &Ref, x: f64, y: f64) -> Result<(i32, i32)> {
        Ok(self.read(hwnd).and_then(|f| f.spots.get(&r.frame).copied()).context("the page is not in front")?.at(x, y))
    }

    /// Scrolls what is under a point by this many pixels of the screen. None if the wheel has to do it, else whether anything moved.
    pub fn scroll(&self, hwnd: i64, (x, y): (i32, i32), (dx, dy): (f64, f64), permit: &Permit) -> Result<Option<bool>> {
        let Some(front) = self.read(hwnd).filter(|f| f.view.contains(x, y)) else { return Ok(None) };
        let mut frame = 0;
        for _ in 0..5 {
            let Some(spot) = front.spots.get(&frame) else { return Ok(None) };
            let limit = Duration::from_millis(700);
            let by = (SystemTime::now().duration_since(UNIX_EPOCH)? + limit).as_millis() as u64;
            let tab = lock(&front.conn.pages).tab;
            permit.check()?;
            let r = front.conn.ask(json!({"op": "scroll", "tab": tab, "frame": frame, "by": by, "x": (f64::from(x) - spot.x) / spot.scale, "y": (f64::from(y) - spot.y) / spot.scale, "dx": dx / spot.scale, "dy": dy / spot.scale}), limit)?;
            let Some(into) = r["into"].as_u64() else { return Ok(r["moved"].as_bool()) };
            let pages = lock(&front.conn.pages);
            let Some((f, _)) = pages.frames.get(&frame).and_then(|p| pages.child(p.path.as_deref()?, into as u32)) else { return Ok(None) };
            frame = f;
        }
        Ok(None)
    }

    /// `f` runs when a page of the browser that this window belongs to changes. None: nobody needs any page, and the extension goes quiet.
    pub fn follow(&self, target: Option<(i64, News)>) {
        *lock(&self.listener) = target.map(|(h, f)| (win::pid_of(win::hwnd(h)), f));
        for c in lock(&self.conns).iter() { let _ = c.out.send(json!({"op": "rest"})); *lock(&c.pages) = Pages::default(); }
    }

    fn heard(&self, conn: &Conn, m: Value) {
        if let Some(id) = m["id"].as_u64() {
            if let Some(tx) = lock(&conn.waiting).remove(&id) { let _ = tx.send(m); }
        } else if conn.keep(m) == Some(true) && let Some((_, f)) = lock(&self.listener).as_ref().filter(|(pid, _)| *pid == conn.browser) { f(); }
    }
}

/// For the benchmark, whose browser has no window that anyone could see.
#[doc(hidden)]
pub mod unseen {
    use super::*;
    /// From here on this process cannot focus, click or type.
    pub fn start() { crate::set_dpi_aware(); win::UNSEEN.store(true, SeqCst); }
    pub fn window(title: &str) -> Option<i64> { win::top_level().into_iter().find(|h| win::class(*h) == "Chrome_WidgetWin_1" && win::title(*h).starts_with(title)).map(win::id) }
    pub fn rows(hwnd: i64) -> Option<Vec<(UiElement, Ref)>> {
        Some(web().read(hwnd)?.rows.into_iter().filter_map(|(e, s)| match &s.thing { Thing::Web(r) => Some((e, r.clone())), _ => None }).collect())
    }
}

/// One for the process, listening from the first call on.
pub fn web() -> &'static Web {
    static WEB: OnceLock<Web> = OnceLock::new();
    static STARTED: std::sync::Once = std::sync::Once::new();
    let web = WEB.get_or_init(Web::default);
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("skyfall-web".into()).spawn(|| if let Err(e) = runtime().and_then(|r| r.block_on(serve(web))) { tracing::warn!("no connection to browsers: {e:#}"); });
    });
    web
}

fn runtime() -> Result<tokio::runtime::Runtime> { Ok(tokio::runtime::Builder::new_current_thread().enable_all().build()?) }

/// The same for every start of this very program under this account, and for nothing else.
fn pipe_name() -> Result<String> {
    let me = std::process::id();
    let mut h = DefaultHasher::new();
    (win::user_of(me), win::program(me).context("no path of this program")?.to_lowercase()).hash(&mut h);
    Ok(format!(r"\\.\pipe\skyfall-browser-{:016x}", h.finish()))
}

/// Whether a process is this program, run by the same person.
fn ours(pid: u32) -> bool {
    let me = std::process::id();
    let same = |f: fn(u32) -> Option<String>| f(pid).zip(f(me)).is_some_and(|(a, b)| a.eq_ignore_ascii_case(&b));
    same(win::program) && same(win::user_of)
}

/// The browser that started a process, perhaps through a command prompt.
fn browser_of(pid: u32) -> Option<u32> {
    let mut parents = HashMap::new();
    unsafe {
        let all = win::Handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(all.0, &mut e);
        while more.is_ok() { parents.insert(e.th32ProcessID, e.th32ParentProcessID); more = Process32NextW(all.0, &mut e); }
    }
    let mut p = pid;
    (0..3).find_map(|_| { p = *parents.get(&p)?; win::exe_of(p).is_some_and(|n| BROWSERS.contains(&n.as_str())).then_some(p) })
}

/// A pipe that only this account can open, and only on this PC.
fn listen(name: &str, first: bool) -> Result<NamedPipeServer> {
    let sddl = HSTRING::from(format!("D:P(A;;GA;;;{})", win::user_of(std::process::id()).context("no account")?));
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut sd, None)?;
        let mut a = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
        let r = ServerOptions::new().first_pipe_instance(first).reject_remote_clients(true).create_with_security_attributes_raw(name, (&raw mut a).cast());
        LocalFree(Some(HLOCAL(sd.0)));
        Ok(r?)
    }
}

async fn serve(web: &'static Web) -> Result<()> {
    let name = pipe_name()?;
    let mut server = listen(&name, true)?;
    tokio::task::LocalSet::new().run_until(async move {
        loop {
            // A program that is gone before it was connected must not end this for all browsers.
            let ok = server.connect().await.is_ok();
            let next = loop { match listen(&name, false) { Ok(s) => break s, Err(e) => { tracing::warn!("browser: {e:#}"); tokio::time::sleep(Duration::from_secs(1)).await } } };
            let conn = std::mem::replace(&mut server, next);
            if !ok { continue; }
            tokio::task::spawn_local(async move { if let Err(e) = client(conn, web).await { tracing::debug!("browser: {e:#}"); } });
        }
    }).await
}

async fn client(pipe: NamedPipeServer, web: &'static Web) -> Result<()> {
    let mut pid = 0;
    unsafe { GetNamedPipeClientProcessId(HANDLE(pipe.as_raw_handle()), &mut pid) }?;
    let browser = ours(pid).then(|| browser_of(pid)).flatten().context("rejected a program that no browser started")?;
    let app = win::exe_of(browser).unwrap_or_default();
    let (out, mut queue) = unbounded_channel::<Value>();
    let conn = Arc::new(Conn { browser, app, out, next: AtomicU64::new(1), waiting: Mutex::default(), pages: Mutex::default(), sulking: Mutex::default() });
    // A copy loaded from our folder then looks whether the files there are newer than itself.
    let _ = conn.out.send(json!({"op": "hello"}));
    lock(&web.conns).push(conn.clone());
    let (mut r, mut w) = tokio::io::split(pipe);
    let send = async {
        while let Some(m) = queue.recv().await.filter(|m| !m.is_null()) { let b = m.to_string().into_bytes(); w.write_all(&[&(b.len() as u32).to_ne_bytes()[..], &b].concat()).await?; }
        anyhow::Ok(())
    };
    let receive = async {
        loop {
            let n = r.read_u32_le().await? as usize;
            ensure!(n <= MAX_MESSAGE, "a message of {n} bytes");
            let mut b = vec![0; n];
            r.read_exact(&mut b).await?;
            if let Ok(m) = serde_json::from_slice(&b) { web.heard(&conn, m); }
        }
    };
    let end: Result<()> = tokio::select! { r = send => r, r = receive => r };
    lock(&web.conns).retain(|c| !Arc::ptr_eq(c, &conn));
    // Whoever waits for an answer gets none.
    lock(&conn.waiting).clear();
    end
}

fn origins() -> Vec<String> { IDS.iter().map(|id| format!("chrome-extension://{id}/")).collect() }
/// Whether the browser started this program to talk to an extension. Any extension: a wrong one is refused by `host`, and must not open the app instead.
pub fn is_host() -> bool { std::env::args().nth(1).is_some_and(|a| a.starts_with("chrome-extension://")) }

/// Passes messages on between the browser and Skyjet, once that runs. The browser ends it with the connection.
pub fn host() -> Result<()> {
    ensure!(std::env::args().nth(1).is_some_and(|a| origins().contains(&a)), "only Skyjet's own extension may use this");
    let name = pipe_name()?;
    runtime()?.block_on(async {
        let (mut stdin, mut stdout) = (tokio::io::stdin(), tokio::io::stdout());
        let pipe = loop {
            if let Ok(p) = ClientOptions::new().open(&name) {
                let mut pid = 0;
                unsafe { GetNamedPipeServerProcessId(HANDLE(p.as_raw_handle()), &mut pid) }?;
                if ours(pid) { break p; }
            }
            // Nothing is sent before Skyjet asks, so whatever comes here is the end.
            tokio::select! { _ = stdin.read_u8() => std::process::exit(0), () = tokio::time::sleep(Duration::from_secs(1)) => {} }
        };
        let (mut r, mut w) = tokio::io::split(pipe);
        let _ = tokio::select! { r = tokio::io::copy(&mut stdin, &mut w) => r, r = tokio::io::copy(&mut r, &mut stdout) => r };
        // The reader of stdin cannot be cancelled, so a normal return would hang.
        std::process::exit(0)
    })
}

/// Opens the browser. Its page of extensions cannot be opened from outside: Chrome and Edge show a new tab instead (tried with version 159).
pub fn show(browser: &str) -> Result<()> {
    ensure!(["chrome", "msedge"].contains(&browser), "unknown browser");
    apps::shell_open(&format!("{browser}.exe"), &Gate::new().permit()).recv()?
}

/// Where the extension lies for the browser to load.
pub fn folder(data: &Path) -> PathBuf { data.join("browser-extension") }
fn host_file(data: &Path) -> PathBuf { data.join("browser-host.json") }
/// Whether browsers were allowed to start Skyjet.
pub fn allowed(data: &Path) -> bool { host_file(data).exists() }

fn write(data: &Path) -> Result<()> {
    std::fs::create_dir_all(folder(data))?;
    for (name, bytes) in FILES.map(|(n, t)| (n, t.as_bytes())).into_iter().chain(ICONS) { std::fs::write(folder(data).join(name), bytes)?; }
    let host = json!({"name": HOST, "description": "Skyjet", "path": std::env::current_exe()?, "type": "stdio", "allowed_origins": origins()});
    Ok(std::fs::write(host_file(data), serde_json::to_vec_pretty(&host)?)?)
}

/// Lets browsers of this Windows account start Skyjet for the extension.
pub fn allow(data: &Path) -> Result<()> {
    write(data)?;
    let path = HSTRING::from(host_file(data).as_os_str());
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(KEY), None, REG_SZ.0, Some(path.as_ptr().cast()), (path.len() as u32 + 1) * 2) }.ok()?;
    Ok(())
}
pub fn forbid(data: &Path) -> Result<()> {
    let r = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(KEY)) };
    ensure!(r.is_ok() || r == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND, "Windows did not remove the entry: {}", r.0);
    // Ends the connections there are.
    for c in lock(&web().conns).iter() { let _ = c.out.send(json!({"op": "rest"})); let _ = c.out.send(Value::Null); }
    let _ = std::fs::remove_dir_all(folder(data));
    Ok(std::fs::remove_file(host_file(data))?)
}
/// After an update: the new program and its extension, if the user has allowed the connection before.
pub fn refresh(data: &Path) { if allowed(data) && let Err(e) = write(data) { tracing::warn!("browser extension: {e:#}"); } }

#[cfg(test)]
mod tests {
    use super::*;

    fn page(doc: u32, path: &[u32], w: f64, items: Value) -> Page {
        serde_json::from_value(json!({"doc": doc, "n": 1, "path": path, "url": "https://a.example/", "title": "T", "w": w, "h": 100.0, "dpr": 1.5, "zoom": 1, "more": true, "items": items})).unwrap()
    }

    #[test]
    fn frames_are_laid_into_their_page_on_the_screen() {
        let mut p = Pages::default();
        p.put(7, 0, page(1, &[], 200.0, json!([[1, 1, "button", "Buy", "", 10, 20, 30, 10, 1], [2, 1, "frame", "0", "", 100, 50, 100, 40, 1], [3, 1, "evil", "x", "", 0, 0, 9, 9, 1], [4, 1, "edit", "Code", "hunter2", 0, 90, 50, 30, 5]])));
        p.put(7, 5, page(2, &[0], 200.0, json!([[1, 1, "hyperlink", "In", "https://b.example/", 20, 10, 40, 20, 3], [2, 1, "text", "Cut off", "", 0, 500, 9, 9, 1]])));
        let make = |_, _, el, name: &str| Seen { thing: Thing::None, runtime_id: vec![el as i32], name: name.into() };
        let view = Rect { x: 1000, y: 100, w: 300, h: 150 };
        let mut all = Layout { pages: &p, make: &make, rows: vec![], spots: HashMap::new() };
        all.lay(0, &p.frames[&0], Spot { x: 1000.0, y: 100.0, scale: 1.5 }, view, 0);
        let out = all.rows;
        let got: Vec<_> = out.iter().map(|(e, _)| (e.depth, e.role.as_str(), e.name.as_str(), e.rect)).collect();
        assert_eq!(got, [(0, "document", "T", view), (1, "button", "Buy", Rect { x: 1015, y: 130, w: 45, h: 15 }), (1, "document", "T", Rect { x: 1150, y: 175, w: 150, h: 60 }),
            // Half as large, because the frame is 200 wide and drawn 100 wide.
            (2, "hyperlink", "In", Rect { x: 1165, y: 183, w: 30, h: 15 }), (1, "edit", "Code", Rect { x: 1000, y: 235, w: 75, h: 15 })]);
        assert!(out[4].0.is_password && out[4].0.value.is_none(), "even if a value came");
        assert!(out[3].0.focused && out[0].0.value.as_ref().unwrap().ends_with(skyfall_core::MORE_BELOW));
    }

    #[test]
    fn a_whole_page_keeps_entries_together_and_secrets_out() {
        let to = "https://a.example/dp/1";
        let w = Whole(serde_json::from_value(json!(["Dryer", {"link": "Dryer", "to": to}, " | ₹253", {"link": "₹253", "to": to}, "\nMore ", {"field": "Search", "value": "dryer", "secret": false}, {"field": "Card number", "value": "4111", "secret": false},
            {"field": "Login", "value": "hunter2", "secret": true}, {"frame": 3}, "\nAgain", {"link": "Again", "to": to}])).unwrap());
        assert_eq!(w.text(false), "Dryer | ₹253\nMore [Search: dryer][Card number: (hidden)][Login: (hidden)]\nAgain");
        assert!(w.text(true).starts_with(&format!("Dryer <{to}> | ₹253\n")) && w.text(true).ends_with(&format!("\nAgain <{to}>")));
        assert_eq!(w.links().iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["Dryer", "₹253", "Again"]);
    }

    #[test]
    fn an_older_reading_or_the_frames_of_the_page_before_do_not_stay() {
        let mut p = Pages::default();
        assert!(p.put(1, 0, page(1, &[], 9.0, json!([]))) && p.put(1, 3, page(2, &[0], 9.0, json!([]))) && !p.put(1, 0, page(1, &[], 9.0, json!([]))));
        assert!(p.put(1, 4, page(3, &[0], 9.0, json!([]))) && p.frames.len() == 2, "another frame in the same place");
        assert!(p.put(1, 0, page(4, &[], 9.0, json!([]))) && p.frames.len() == 1);
        assert!(p.put(2, 9, page(5, &[1], 9.0, json!([]))) && p.frames.len() == 1);
    }

    #[test]
    fn only_the_window_that_shows_the_page() {
        for w in ["My  page - Google Chrome", "My page and 3 more pages - Work - Microsoft\u{200b} Edge", "My page"] { assert!(titled(w, "My page"), "{w}"); }
        for (w, p) in [("My page - Google Chrome (Incognito)", "My page"), ("My page - [InPrivate] - Microsoft Edge", "My page"), ("Other - Google Chrome", "My page"), ("x", "")] { assert!(!titled(w, p), "{w}"); }
    }

    #[test]
    fn the_pipe_is_for_this_program_only() {
        let me = std::process::id();
        assert!(ours(me) && !ours(4) && browser_of(me).is_none());
        let mut other = std::process::Command::new("cmd").args(["/c", "pause"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
        let theirs = ours(other.id());
        other.kill().and_then(|()| other.wait()).unwrap();
        assert!(!theirs, "another program of the same account");
        runtime().unwrap().block_on(async {
            let name = format!("{}-test-{me}", pipe_name().unwrap());
            let server = listen(&name, true).unwrap();
            assert!(listen(&name, true).is_err(), "nobody else can sit on the name");
            let client = ClientOptions::new().open(&name).unwrap();
            let mut pid = 0;
            unsafe { GetNamedPipeServerProcessId(HANDLE(client.as_raw_handle()), &mut pid) }.unwrap();
            assert_eq!(pid, me);
            drop(server);
        });
    }

    #[test]
    fn the_extension_is_the_one_the_host_accepts() {
        let m: Value = serde_json::from_str(FILES[0].1).unwrap();
        assert_eq!(m["incognito"], "not_allowed");
        assert!(m["icons"].as_object().unwrap().values().all(|i| ICONS.iter().any(|(n, _)| i == n)), "an icon that is missing keeps the extension from loading");
        assert_eq!(m["permissions"], json!(["nativeMessaging"]));
        assert!(IDS.iter().all(|id| id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))), "a store shows its id as 32 letters from a to p");
        assert!(origins().contains(&"chrome-extension://kbooepfinfbmojnccpacpbeidabipdhe/".into()), "copies loaded from the folder stay connected");
        assert!(FILES[1].1.contains(&format!("connectNative('{HOST}')")) && KEY.ends_with(HOST));
    }
}
