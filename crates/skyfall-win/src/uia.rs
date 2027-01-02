//! UI Automation on a worker thread that is abandoned and replaced when an app hangs it.
use crate::{web::{self, MAX_ELEMENTS}, win};
use anyhow::{Result, anyhow, bail, ensure};
use skyfall_core::{Permit, Rect, UiElement, guard::secret_field, lock};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, atomic::{AtomicBool, Ordering::SeqCst}, mpsc::{RecvTimeoutError, Sender, channel}},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::POINT,
    System::{
        Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, SAFEARRAY},
        Ole::{SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound},
        Variant::VARIANT,
    },
    UI::{Accessibility::*, WindowsAndMessaging::IsWindow},
};
use windows::core::{BSTR, ComObject, Interface, Ref, implement};

/// Stops very large pages; what was found so far is still returned.
const INSPECT_BUDGET: Duration = Duration::from_millis(1500);
const PAGE_BUDGET: Duration = Duration::from_millis(2200);
const MAX_VALUE: usize = 500;
const MAX_TEXT: i32 = 100_000;

type Job = Box<dyn FnOnce(&mut State) + Send>;
struct Worker { jobs: Sender<Job>, generation: u64 }
pub struct Uia { worker: Mutex<Worker>, pub book: Book }

/// What a row stands for: something Windows describes, or an element of a page that the browser extension told of.
pub enum Thing { Windows(IUIAutomationElement), Web(web::Ref) }
pub struct Seen { pub thing: Thing, pub runtime_id: Vec<i32>, pub name: String }
// UI Automation's client objects may be used from any thread of the multithreaded apartment, where all of ours are.
unsafe impl Send for Seen {}
unsafe impl Sync for Seen {}
pub type Row = (UiElement, Arc<Seen>);
pub fn of_page((e, r): (UiElement, web::Ref)) -> Row { let seen = Seen { runtime_id: r.identity().into(), name: e.name.clone(), thing: Thing::Web(r) }; (e, Arc::new(seen)) }

/// Numbers for the elements of each window. An element keeps its number for as long as it exists.
#[derive(Default)]
struct Ids { next: u32, by_runtime_id: HashMap<Vec<i32>, u32>, told: HashMap<u32, Arc<Seen>> }
#[derive(Clone, Default)]
pub struct Book(Arc<Mutex<HashMap<i64, Ids>>>);

impl Book {
    fn open(&self) -> MutexGuard<'_, HashMap<i64, Ids>> { lock(&self.0) }

    pub fn number(&self, hwnd: i64, rows: &mut [Row]) {
        let mut book = self.open();
        book.retain(|h, _| *h == hwnd || unsafe { IsWindow(Some(win::hwnd(*h))) }.as_bool());
        let ids = book.entry(hwnd).or_default();
        let mut used = HashSet::new();
        for (e, seen) in rows.iter_mut() {
            let known = ids.by_runtime_id.get(&seen.runtime_id).copied();
            // Two elements that claim the same identity must not share a number.
            e.id = known.filter(|id| !used.contains(id)).unwrap_or_else(|| { ids.next += 1; ids.next });
            if known.is_none() { ids.by_runtime_id.insert(seen.runtime_id.clone(), e.id); }
            used.insert(e.id);
        }
        // Pages that keep replacing their content would otherwise fill this up.
        if ids.by_runtime_id.len() > 4 * MAX_ELEMENTS { ids.by_runtime_id.retain(|_, id| used.contains(id)); }
    }

    /// The element of a page and its name, if that is what the caller was shown under this number.
    pub fn on_page(&self, hwnd: i64, id: u32) -> Option<(web::Ref, String)> {
        match &**self.open().get(&hwnd)?.told.get(&id)? { Seen { thing: Thing::Web(r), name, .. } => Some((r.clone(), name.clone())), _ => None }
    }

    /// The number under which the caller was shown this.
    pub fn number_of(&self, hwnd: i64, runtime_id: &[i32]) -> Option<u32> {
        self.open().get(&hwnd)?.told.iter().find(|(_, s)| s.runtime_id == runtime_id).map(|(id, _)| *id)
    }

    /// Records what the caller is shown. Only that can be acted on, and only while it still has the name it was shown with.
    pub fn tell(&self, hwnd: i64, rows: &[Row]) -> Vec<UiElement> {
        self.open().entry(hwnd).or_default().told = rows.iter().map(|(e, s)| (e.id, s.clone())).collect();
        rows.iter().map(|(e, _)| e.clone()).collect()
    }
}

/// Told about every change in the followed window. The flag says whether the app itself reported it, rather than Windows.
pub type Signal = Arc<dyn Fn(bool) + Send + Sync>;

#[implement(IUIAutomationStructureChangedEventHandler, IUIAutomationPropertyChangedEventHandler, IUIAutomationEventHandler, IUIAutomationFocusChangedEventHandler)]
struct Ear(Signal);
impl IUIAutomationStructureChangedEventHandler_Impl for Ear_Impl {
    fn HandleStructureChangedEvent(&self, _: Ref<IUIAutomationElement>, _: StructureChangeType, _: *const SAFEARRAY) -> windows::core::Result<()> { (self.0)(true); Ok(()) }
}
impl IUIAutomationPropertyChangedEventHandler_Impl for Ear_Impl {
    fn HandlePropertyChangedEvent(&self, _: Ref<IUIAutomationElement>, _: UIA_PROPERTY_ID, _: &VARIANT) -> windows::core::Result<()> { (self.0)(true); Ok(()) }
}
impl IUIAutomationEventHandler_Impl for Ear_Impl {
    fn HandleAutomationEvent(&self, _: Ref<IUIAutomationElement>, _: UIA_EVENT_ID) -> windows::core::Result<()> { (self.0)(true); Ok(()) }
}
impl IUIAutomationFocusChangedEventHandler_Impl for Ear_Impl {
    fn HandleFocusChangedEvent(&self, _: Ref<IUIAutomationElement>) -> windows::core::Result<()> { (self.0)(false); Ok(()) }
}

/// Much longer than an event waits in the queue.
const RETIRED: Duration = Duration::from_secs(30);
struct Followed { root: IUIAutomationElement, group: IUIAutomationEventHandlerGroup, focus: IUIAutomationFocusChangedEventHandler }

struct State {
    auto: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    /// Brings the children along.
    deep: IUIAutomationCacheRequest,
    visible: IUIAutomationCondition,
    walker: IUIAutomationTreeWalker,
    book: Book,
    followed: Option<Followed>,
    /// No longer followed. Windows may still have an event for them in its queue, and has ended the process over one whose listener was gone.
    retired: Vec<(Instant, Followed)>,
    /// How many more times to wait for the page of a browser window.
    waits: HashMap<i64, u8>,
    /// What `place` found last.
    scroller: Option<IUIAutomationElement>,
}

/// How far something is scrolled down, in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Place { pub at: f64, pub max: f64, pub view: f64 }
impl Place {
    /// The percentages that UI Automation gives: how far down, and how much of the whole is in view.
    fn new(at: f64, view: f64, height: f64) -> Option<Self> {
        ((0.0..=100.0).contains(&at) && view > 0.0 && view < 100.0 && height > 0.0).then(|| { let max = height * (100.0 / view - 1.0); Self { at: at / 100.0 * max, max, view: height } })
    }

    /// Whole notches from here to `goal`, or to the end if that comes first. 0 also when it went too far.
    pub fn missing(&self, goal: f64, way: f64, notch: f64) -> i32 {
        let left = goal.clamp(0.0, self.max) - self.at;
        // Rounded up at an end, which is only reached with the last bit.
        let n = if goal < 0.0 || goal > self.max { (left.abs() / notch - 0.05).ceil() } else { (left.abs() / notch + 0.05).floor() };
        if left * way > 0.0 { n.max(0.0) as i32 * way.signum() as i32 } else { 0 }
    }
}

/// Set once the caller stopped waiting, so that a late worker does not act behind its back.
#[derive(Clone)]
struct Live { permit: Permit, abandoned: Arc<AtomicBool> }
impl Live {
    fn check(&self) -> Result<()> {
        self.permit.check()?;
        ensure!(!self.abandoned.load(SeqCst), "too late");
        Ok(())
    }
}

/// How an element was operated.
pub enum Acted {
    Done { verified: bool, detail: String },
    /// No usable pattern: do it with the mouse or keyboard at this point. `filled`: the text is in already, but the page was not told.
    ByHand { at: (i32, i32), name: String, filled: bool },
}

/// What the frame of a browser window says about itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Browser { pub address: Option<String>, pub tabs: usize }
pub struct Tab { element: IUIAutomationElement, pub name: String }
// As for `Seen`.
unsafe impl Send for Tab {}

fn spawn(generation: u64, book: Book) -> Worker {
    let (jobs, rx) = channel::<Job>();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        match State::new(book) {
            // Ends when the sender is replaced, or when the process does.
            Ok(mut s) => {
                while let Ok(job) = rx.recv() { job(&mut s); }
                // Windows may still call a listener for a moment after it was taken away.
                let _ = s.follow(None);
                std::thread::sleep(RETIRED);
            }
            Err(e) => tracing::error!("UI Automation is unavailable: {e:#}"),
        }
    });
    Worker { jobs, generation }
}

impl Uia {
    /// Workers that share a book agree on the ids.
    pub fn new(book: Book) -> Self { Self { worker: Mutex::new(spawn(0, book.clone())), book } }

    fn call<T: Send + 'static>(&self, limit: Duration, f: impl FnOnce(&mut State) -> Result<T> + Send + 'static) -> Result<T> {
        let (tx, rx) = channel();
        let generation = {
            let w = lock(&self.worker);
            let _ = w.jobs.send(Box::new(move |s| { let _ = tx.send(f(s)); }));
            w.generation
        };
        rx.recv_timeout(limit).unwrap_or_else(|e| {
            let mut w = lock(&self.worker);
            if w.generation == generation { *w = spawn(generation + 1, self.book.clone()); }
            bail!(match e {
                RecvTimeoutError::Timeout => "the app did not answer UI Automation in time",
                RecvTimeoutError::Disconnected => "UI Automation failed; try again",
            })
        })
    }

    fn act<T: Send + 'static>(&self, permit: &Permit, f: impl FnOnce(&mut State, &Live) -> Result<T> + Send + 'static) -> Result<T> {
        let live = Live { permit: permit.clone(), abandoned: Arc::default() };
        let theirs = live.clone();
        let r = self.call(Duration::from_secs(5), move |s| f(s, &theirs));
        live.abandoned.store(true, SeqCst);
        r
    }

    pub fn inspect(&self, hwnd: i64) -> Result<Vec<Row>> { self.call(Duration::from_secs(5), move |s| s.inspect(hwnd)) }

    /// What a window shows now, without waiting for a page that is still being built. Never misses a field, however long the page is.
    pub fn glance(&self, hwnd: i64) -> Result<Vec<UiElement>> {
        self.call(Duration::from_secs(2), move |s| {
            let end = Instant::now() + INSPECT_BUDGET;
            let mut all: Vec<UiElement> = s.walk(hwnd, end, None)?.0.into_iter().map(|r| r.0).collect();
            if all.len() >= MAX_ELEMENTS || Instant::now() > end { all.extend(s.fields(hwnd)?); }
            Ok(all)
        })
    }
    pub fn page_text(&self, hwnd: i64) -> Result<String> {
        self.call(Duration::from_secs(4), move |s| unsafe {
            let is = |t: UIA_CONTROLTYPE_ID| s.auto.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(t.0));
            let page = s.auto.ElementFromHandle(win::hwnd(hwnd))?.FindFirst(TreeScope_Subtree, &is(UIA_DocumentControlTypeId)?)?;
            if page.CurrentIsPassword()?.as_bool() { bail!("a password is not read"); }
            let mut text = page.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)?.DocumentRange()?.GetText(MAX_TEXT)?.to_string();
            // What was typed into a field for a card or a code is part of that text.
            let fields = page.FindAllBuildCache(TreeScope_Descendants, &is(UIA_EditControlTypeId)?, &s.cache)?;
            for i in 0..fields.Length()? {
                let e = fields.GetElement(i)?;
                if !secret_field(&describe(&e, 0, 0)) { continue; }
                let typed = cached_text(&e, UIA_ValueValuePropertyId).unwrap_or_default();
                if !typed.trim().is_empty() { text = text.replace(typed.trim(), "(hidden)"); }
            }
            Ok(text)
        })
    }
    /// Name and address of all links of the page, in its order, wherever it is scrolled to.
    pub fn links(&self, hwnd: i64) -> Result<Vec<(String, String)>> {
        self.call(Duration::from_secs(4), move |s| unsafe {
            let is = |t: UIA_CONTROLTYPE_ID| s.auto.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(t.0));
            let page = s.auto.ElementFromHandle(win::hwnd(hwnd))?.FindFirst(TreeScope_Descendants, &is(UIA_DocumentControlTypeId)?)?;
            let found = page.FindAllBuildCache(TreeScope_Descendants, &is(UIA_HyperlinkControlTypeId)?, &s.cache)?;
            (0..found.Length()?).map(|i| { let e = found.GetElement(i)?; Ok((e.CachedName().unwrap_or_default().to_string(), cached_text(&e, UIA_ValueValuePropertyId).unwrap_or_default())) }).collect()
        })
    }
    /// Only the fields in which something can be entered.
    pub fn fields(&self, hwnd: i64) -> Result<Vec<UiElement>> { self.call(Duration::from_millis(500), move |s| s.fields(hwnd)) }
    /// The window without the page in it, and where among its rows the page belongs.
    pub fn frame(&self, hwnd: i64, page: Rect) -> Result<(Vec<Row>, usize)> { self.call(Duration::from_secs(2), move |s| s.walk(hwnd, Instant::now() + INSPECT_BUDGET, Some(page))) }

    /// Presses what a page has just given the focus. None if Windows does not hear of that in time.
    pub fn press_focused(&self, hwnd: i64, name: &str, permit: &Permit) -> Result<Option<Acted>> {
        let name = name.to_owned();
        self.act(permit, move |s, live| {
            let squash = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
            let end = Instant::now() + Duration::from_millis(250);
            loop {
                live.check()?;
                if let Ok(e) = unsafe { s.auto.GetFocusedElementBuildCache(&s.cache) } {
                    let d = describe(&e, 0, 0);
                    if !d.is_password && d.role != "document" && squash(&d.name) == squash(&name) && s.window_of(&e) == Some(hwnd) { return s.press(&e, name, hwnd, live).map(Some); }
                }
                if Instant::now() > end { return Ok(None); }
                std::thread::sleep(Duration::from_millis(5));
            }
        })
    }

    /// Reports changes in this window, and focus changes anywhere, until another window or none is followed.
    pub fn follow(&self, target: Option<(i64, Signal)>) -> Result<()> { self.call(Duration::from_secs(5), move |s| s.follow(target)) }

    pub fn at(&self, x: i32, y: i32) -> Result<Option<UiElement>> {
        self.call(Duration::from_secs(2), move |s| unsafe {
            let look = || -> Result<UiElement> { Ok(describe(&s.actionable(s.auto.ElementFromPointBuildCache(POINT { x, y }, &s.cache)?), 0, 0)) };
            let e = look()?;
            // A browser may answer with a frame at first, and with what is really there a moment later.
            if control(&e.role) && e.role != "document" || !e.name.is_empty() { return Ok(Some(e)); }
            std::thread::sleep(Duration::from_millis(25));
            Ok(Some(look().unwrap_or(e)))
        })
    }

    pub fn focused(&self) -> Result<Option<UiElement>> {
        self.call(Duration::from_secs(2), |s| Ok(unsafe { s.auto.GetFocusedElementBuildCache(&s.cache) }.ok().map(|e| describe(&e, 0, 0))))
    }

    pub fn selected_text(&self) -> Result<Option<String>> {
        self.call(Duration::from_secs(2), |s| unsafe {
            let Some(pattern) = s.focused_text_pattern() else { return Ok(None) };
            let ranges = pattern.GetSelection()?;
            let mut out = vec![];
            for i in 0..ranges.Length()? { out.push(ranges.GetElement(i)?.GetText(MAX_TEXT)?.to_string()); }
            Ok(Some(out.join("\n")).filter(|t| !t.is_empty()))
        })
    }

    /// Text of the focused field, to confirm that typing arrived. None when it cannot or must not be read.
    pub fn focused_text(&self) -> Option<String> {
        // Patient, because an app that is still starting answers late, and giving up means typing blind.
        self.call(Duration::from_secs(3), |s| unsafe {
            if let Some(p) = s.focused_text_pattern() { return Ok(Some(p.DocumentRange()?.GetText(MAX_TEXT)?.to_string())); }
            let e = s.auto.GetFocusedElement()?;
            if e.CurrentIsPassword()?.as_bool() { return Ok(None); }
            Ok(e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).and_then(|v| v.CurrentValue()).ok().map(|v| v.to_string()))
        }).ok().flatten()
    }

    /// Where the scrolling area under this point is, or without a point, the one from the last time.
    pub fn place(&self, hwnd: i64, point: Option<(i32, i32)>) -> Option<Place> {
        self.call(Duration::from_secs(1), move |s| unsafe {
            if let Some((x, y)) = point { s.scroller = s.scroller_at(hwnd, x, y); }
            let e = s.scroller.as_ref().ok_or_else(|| anyhow!("nothing scrolls here"))?;
            let p = e.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)?;
            let r = e.CurrentBoundingRectangle()?;
            Ok(Place::new(p.CurrentVerticalScrollPercent()?, p.CurrentVerticalViewSize()?, f64::from(r.bottom - r.top)))
        }).ok().flatten()
    }

    pub fn browser(&self, hwnd: i64) -> Option<Browser> { self.tabs(hwnd).map(|b| b.0) }
    pub fn tabs(&self, hwnd: i64) -> Option<(Browser, Vec<Tab>)> { self.call(Duration::from_secs(2), move |s| s.browser(hwnd)).ok() }

    /// Which of these tabs is the one shown.
    pub fn selected(&self, tabs: &[Tab]) -> Option<usize> {
        let all: Vec<Tab> = tabs.iter().map(|t| Tab { element: t.element.clone(), name: String::new() }).collect();
        self.call(Duration::from_secs(1), move |_| Ok(all.iter().position(|t| unsafe { t.element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId).and_then(|p| p.CurrentIsSelected()) }.is_ok_and(|b| b.as_bool())))).ok().flatten()
    }

    pub fn select(&self, tab: &Tab, permit: &Permit) -> Result<()> {
        let tab = Tab { element: tab.element.clone(), name: String::new() };
        self.act(permit, move |_, live| unsafe {
            // All of it, since the closure would otherwise take only the element, which is not Send.
            let tab = tab;
            live.check()?;
            if let Ok(p) = tab.element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
                && p.Select().is_ok() && crate::poll(Duration::from_millis(250), || p.CurrentIsSelected().is_ok_and(|b| b.as_bool())) { return Ok(()); }
            live.check()?;
            Ok(tab.element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke()?)
        })
    }

    /// Whether the keys go to a field of the browser itself, not to one inside the page.
    pub fn in_address_bar(&self, hwnd: i64) -> bool {
        self.call(Duration::from_millis(500), move |s| unsafe {
            let mut e = s.auto.GetFocusedElementBuildCache(&s.cache)?;
            if !matches!(role(e.CachedControlType()?), "edit" | "combobox") { return Ok(false); }
            loop {
                if role(e.CachedControlType()?) == "document" { return Ok(false); }
                if win::id(e.CurrentNativeWindowHandle()?) == hwnd { return Ok(true); }
                e = s.walker.GetParentElementBuildCache(&e, &s.cache)?;
            }
        }).unwrap_or(false)
    }

    /// The entries that the window of the Windows search shows, in order: automation id, name, and whether Enter opens it.
    pub fn found(&self, hwnd: i64) -> Vec<(String, String, bool)> {
        self.call(Duration::from_millis(500), move |s| unsafe {
            let entry = s.auto.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ListItemControlTypeId.0))?;
            let cache = s.auto.CreateCacheRequest()?;
            for p in [UIA_NamePropertyId, UIA_AutomationIdPropertyId, UIA_ClassNamePropertyId, UIA_SelectionItemIsSelectedPropertyId] { cache.AddProperty(p)?; }
            let all = s.auto.ElementFromHandle(win::hwnd(hwnd))?.FindAllBuildCache(TreeScope_Descendants, &entry, &cache)?;
            // The page's own menus are list items too, but the arrow keys pass them by.
            (0..all.Length()?).map(|i| all.GetElement(i)).filter(|e| !e.as_ref().is_ok_and(|e| e.CachedClassName().is_ok_and(|c| !c.to_string().contains("selectable")))).map(|e| {
                let e = e?;
                Ok((e.CachedAutomationId()?.to_string(), e.CachedName()?.to_string(), bool::try_from(&e.GetCachedPropertyValue(UIA_SelectionItemIsSelectedPropertyId)?)?))
            }).collect()
        }).unwrap_or_default()
    }

    pub fn is_focused(&self, hwnd: i64, id: u32) -> bool {
        self.call(Duration::from_secs(1), move |s| unsafe {
            let (e, _) = s.recheck(hwnd, id)?;
            let focused = s.auto.GetFocusedElement()?;
            // A combo box hands the focus to the field inside it.
            Ok(s.auto.CompareElements(&e, &focused)?.as_bool()
                || s.auto.ControlViewWalker()?.GetParentElement(&focused).is_ok_and(|p| s.auto.CompareElements(&e, &p).is_ok_and(|same| same.as_bool())))
        }).unwrap_or(false)
    }

    /// Whether the element's own value is this text. A drop-down list has a value but no text to read.
    pub fn holds(&self, hwnd: i64, id: u32, text: &str) -> bool {
        let text = text.to_owned();
        self.call(Duration::from_secs(1), move |s| unsafe {
            let (e, _) = s.recheck(hwnd, id)?;
            Ok(!e.CurrentIsPassword()?.as_bool() && same_text(&e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)?.CurrentValue()?.to_string(), &text))
        }).unwrap_or(false)
    }

    pub fn invoke(&self, hwnd: i64, id: u32, permit: &Permit) -> Result<Acted> { self.act(permit, move |s, live| { let (e, name) = s.recheck(hwnd, id)?; s.press(&e, name, hwnd, live) }) }
    pub fn set_text(&self, hwnd: i64, id: u32, text: String, permit: &Permit) -> Result<Acted> { self.act(permit, move |s, live| s.set_text(hwnd, id, &text, live)) }
}

fn cached_text(e: &IUIAutomationElement, p: UIA_PROPERTY_ID) -> Option<String> {
    unsafe { e.GetCachedPropertyValue(p) }.ok().and_then(|v| BSTR::try_from(&v).ok()).map(|b| b.to_string()).filter(|s| !s.is_empty())
}

fn runtime_id(e: &IUIAutomationElement) -> Result<Vec<i32>> {
    unsafe {
        let a = e.GetRuntimeId()?;
        ensure!(!a.is_null(), "the element has no identity");
        let read = || -> windows::core::Result<Vec<i32>> {
            (SafeArrayGetLBound(a, 1)?..=SafeArrayGetUBound(a, 1)?).map(|i| {
                let mut v = 0i32;
                SafeArrayGetElement(a, &i, (&raw mut v).cast())?;
                Ok(v)
            }).collect()
        };
        let r = read();
        let _ = SafeArrayDestroy(a);
        Ok(r?)
    }
}

const ROLES: [&str; 41] = [
    "button", "calendar", "checkbox", "combobox", "edit", "hyperlink", "image", "listitem", "list", "menu", "menubar", "menuitem", "progressbar",
    "radiobutton", "scrollbar", "slider", "spinner", "statusbar", "tab", "tabitem", "text", "toolbar", "tooltip", "tree", "treeitem", "custom",
    "group", "thumb", "datagrid", "dataitem", "document", "splitbutton", "window", "pane", "header", "headeritem", "table", "titlebar", "separator",
    "semanticzoom", "appbar",
];
fn role(t: UIA_CONTROLTYPE_ID) -> &'static str { ROLES.get((t.0 - UIA_ButtonControlTypeId.0) as usize).copied().unwrap_or("custom") }

fn control(role: &str) -> bool {
    matches!(role, "button" | "checkbox" | "combobox" | "edit" | "hyperlink" | "listitem" | "menuitem" | "radiobutton" | "slider" | "spinner" | "tabitem"
        | "treeitem" | "dataitem" | "document" | "splitbutton")
}

fn clip(s: String, max: usize) -> String {
    match s.char_indices().nth(max) { Some((i, _)) => format!("{}…", &s[..i]), None => s }
}

/// Reads only cached properties, so it costs no call into the other app.
fn describe(e: &IUIAutomationElement, id: u32, depth: u8) -> UiElement {
    unsafe {
        let role = e.CachedControlType().map_or("custom", role);
        // A field that will not say counts as a password.
        let is_password = e.CachedIsPassword().map_or(true, |b| b.as_bool());
        let text = |p| cached_text(e, p);
        let value = match role {
            _ if is_password => None,
            "checkbox" => e.GetCachedPropertyValue(UIA_ToggleToggleStatePropertyId).ok().and_then(|v| i32::try_from(&v).ok())
                .map(|t| if t == ToggleState_On.0 { "on" } else { "off" }.to_string()),
            _ => text(UIA_ValueValuePropertyId).map(|v| clip(v, MAX_VALUE)),
        };
        // Only what is on screen gets listed, so say when there is more to read. shortcut: whole pages only, not scrolling areas inside one; those are often unnamed and left out.
        let scrolled = e.GetCachedPropertyValue(UIA_ScrollVerticalScrollPercentPropertyId).ok().and_then(|v| f64::try_from(&v).ok());
        let value = if role == "document" && !is_password && scrolled.is_some_and(more_below) { Some(format!("{}{}", value.unwrap_or_default(), skyfall_core::MORE_BELOW)) } else { value };
        let mut e = UiElement {
            id, depth, role: role.into(), value, is_password,
            name: clip(e.CachedName().unwrap_or_default().to_string(), MAX_VALUE),
            rect: e.CachedBoundingRectangle().map(win::rect).unwrap_or_default(),
            enabled: e.CachedIsEnabled().is_ok_and(|b| b.as_bool()),
            focused: e.CachedHasKeyboardFocus().is_ok_and(|b| b.as_bool()),
        };
        // Card numbers and codes, as in pictures.
        if secret_field(&e) { e.value = None; }
        e
    }
}

/// Of the scroll position in percent, which is negative where nothing scrolls.
fn more_below(percent: f64) -> bool { (0.0..99.0).contains(&percent) }

fn useful(e: &UiElement, parent: &str) -> bool {
    if e.rect.w <= 0 || e.rect.h <= 0 { return false; }
    let named = !e.name.trim().is_empty();
    match e.role.as_str() {
        // A button's own label would only repeat the button.
        "text" | "image" => named && e.name != parent,
        r => named || control(r),
    }
}

/// Windows sets UI Automation up with a process's first client and takes it down with the last. Another thread that
/// starts during either often gets "unspecified error", so the first one is made alone and never released.
fn create() -> windows::core::Result<IUIAutomation> {
    static SET_UP: Mutex<bool> = Mutex::new(false);
    let new = || unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) };
    let mut set_up = lock(&SET_UP);
    if !*set_up {
        let first = new()?;
        unsafe { first.CreateCacheRequest() }?;
        std::mem::forget(first);
        *set_up = true;
    }
    new()
}

impl State {
    fn new(book: Book) -> Result<Self> {
        unsafe {
            let auto = create()?;
            let limits: IUIAutomation2 = auto.cast()?;
            limits.SetConnectionTimeout(2000)?;
            limits.SetTransactionTimeout(2000)?;
            let cache = auto.CreateCacheRequest()?;
            for p in [
                UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_BoundingRectanglePropertyId, UIA_IsEnabledPropertyId, UIA_HasKeyboardFocusPropertyId,
                UIA_IsPasswordPropertyId, UIA_ValueValuePropertyId, UIA_ToggleToggleStatePropertyId, UIA_RuntimeIdPropertyId, UIA_IsOffscreenPropertyId,
                UIA_ScrollVerticalScrollPercentPropertyId,
            ] { cache.AddProperty(p)?; }
            let deep = cache.Clone()?;
            deep.SetTreeScope(TreeScope(TreeScope_Element.0 | TreeScope_Children.0))?;
            let visible = auto.CreateAndCondition(&auto.ControlViewCondition()?, &auto.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?)?;
            let walker = auto.ControlViewWalker()?;
            Ok(Self { auto, cache, deep, visible, walker, book, followed: None, retired: vec![], waits: HashMap::new(), scroller: None })
        }
    }

    fn inspect(&mut self, hwnd: i64) -> Result<Vec<Row>> {
        let start = Instant::now();
        let mut r = self.walk(hwnd, start + INSPECT_BUDGET, None)?.0;
        // Browsers and Electron apps build their page tree only after the first question, and slowly on a busy computer.
        // Some have none at all, so a window is waited for only so often.
        let waits = self.waits.entry(hwnd).or_insert(3);
        let web = *waits > 0 && win::is_chromium(win::hwnd(hwnd));
        if web { *waits -= 1; }
        let page = |v: &[Row]| v.iter().position(|e| e.0.role == "document").is_some_and(|i| v.get(i + 1).is_some_and(|n| n.0.depth > v[i].0.depth));
        // Someone else may have brought it to the front.
        if web && !page(&r) && win::foreground() == win::hwnd(hwnd) { win::wake(win::hwnd(hwnd)); }
        while web && !page(&r) && start.elapsed() < PAGE_BUDGET {
            std::thread::sleep(Duration::from_millis(60));
            r = self.walk(hwnd, Instant::now() + INSPECT_BUDGET, None)?.0;
        }
        self.book.number(hwnd, &mut r);
        Ok(r)
    }

    fn follow(&mut self, target: Option<(i64, Signal)>) -> Result<()> {
        unsafe {
            let auto: IUIAutomation6 = self.auto.cast()?;
            if let Some(f) = self.followed.take() {
                // Fails when the window is gone, and its handlers with it.
                let _ = auto.RemoveEventHandlerGroup(&f.root, &f.group);
                let _ = auto.RemoveFocusChangedEventHandler(&f.focus);
                self.retired.retain(|r| r.0.elapsed() < RETIRED);
                self.retired.push((Instant::now(), f));
            }
            let Some((hwnd, signal)) = target else { return Ok(()) };
            let root = auto.ElementFromHandle(win::hwnd(hwnd))?;
            let ear = ComObject::new(Ear(signal));
            let group = auto.CreateEventHandlerGroup()?;
            group.AddStructureChangedEventHandler(TreeScope_Subtree, None, &ear.to_interface::<IUIAutomationStructureChangedEventHandler>())?;
            group.AddPropertyChangedEventHandler(TreeScope_Subtree, None, &ear.to_interface::<IUIAutomationPropertyChangedEventHandler>(),
                &[UIA_NamePropertyId, UIA_ValueValuePropertyId, UIA_ToggleToggleStatePropertyId, UIA_IsEnabledPropertyId])?;
            for e in [UIA_Text_TextChangedEventId, UIA_LayoutInvalidatedEventId, UIA_SelectionItem_ElementSelectedEventId] {
                group.AddAutomationEventHandler(e, TreeScope_Subtree, None, &ear.to_interface::<IUIAutomationEventHandler>())?;
            }
            auto.AddEventHandlerGroup(&root, &group)?;
            let focus = ear.to_interface();
            auto.AddFocusChangedEventHandler(None, &focus)?;
            self.followed = Some(Followed { root, group, focus });
        }
        Ok(())
    }

    fn scroller_at(&self, hwnd: i64, x: i32, y: i32) -> Option<IUIAutomationElement> {
        let scrolls = |e: &IUIAutomationElement| unsafe { e.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId).and_then(|p| p.CurrentVerticallyScrollable()) }.is_ok_and(|b| b.as_bool());
        unsafe {
            let mut e = self.auto.ElementFromPoint(POINT { x, y }).ok();
            for _ in 0..30 {
                let Some(cur) = e else { break };
                if scrolls(&cur) { return Some(cur); }
                e = self.walker.GetParentElement(&cur).ok();
            }
            // A browser may answer with its frame at first.
            let page = self.auto.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_DocumentControlTypeId.0)).ok()?;
            self.auto.ElementFromHandle(win::hwnd(hwnd)).ok()?.FindFirst(TreeScope_Descendants, &page).ok().filter(scrolls)
        }
    }

    /// The visible children, last first. When they did not come along, theirs do.
    fn children(&self, e: &IUIAutomationElement, cached: bool) -> impl Iterator<Item = IUIAutomationElement> + use<> {
        let kids = unsafe { if cached { e.GetCachedChildren() } else { e.FindAllBuildCache(TreeScope_Children, &self.visible, &self.deep) } }.ok();
        let n = kids.as_ref().map_or(0, |k| unsafe { k.Length() }.unwrap_or(0));
        (0..n).rev().filter_map(move |i| unsafe { kids.as_ref()?.GetElement(i) }.ok()).filter(|k| !unsafe { k.CachedIsOffscreen() }.is_ok_and(|b| b.as_bool()))
    }

    fn browser(&self, hwnd: i64) -> Result<(Browser, Vec<Tab>)> {
        let end = Instant::now() + Duration::from_millis(700);
        let (mut found, mut tabs, mut empty) = (Browser::default(), vec![], false);
        let mut stack = vec![(unsafe { self.auto.ElementFromHandleBuildCache(win::hwnd(hwnd), &self.deep) }?, true)];
        while let Some((e, cached)) = stack.pop() {
            match unsafe { e.CachedControlType() }.map_or("custom", role) {
                // The page itself: large, and its own fields must not pass for the address bar.
                "document" => continue,
                "tabitem" => { found.tabs += 1; tabs.push(Tab { name: unsafe { e.CachedName() }.unwrap_or_default().to_string(), element: e }); continue; }
                "edit" | "combobox" if found.address.is_none() => { found.address = describe(&e, 0, 0).value; empty = true; }
                _ => {}
            }
            stack.extend(self.children(&e, cached).map(|k| (k, !cached)));
            if Instant::now() > end { return Ok((found, tabs)); }
        }
        // An empty field has no value. Only after a look at all of them is that the address of an empty tab.
        if empty { found.address.get_or_insert_default(); }
        Ok((found, tabs))
    }

    fn fields(&self, hwnd: i64) -> Result<Vec<UiElement>> {
        unsafe {
            let is = |p, v: VARIANT| self.auto.CreatePropertyCondition(p, &v);
            let mut any = is(UIA_IsPasswordPropertyId, VARIANT::from(true))?;
            for t in [UIA_EditControlTypeId, UIA_ComboBoxControlTypeId, UIA_SpinnerControlTypeId] { any = self.auto.CreateOrCondition(&any, &is(UIA_ControlTypePropertyId, VARIANT::from(t.0))?)?; }
            let found = self.auto.ElementFromHandle(win::hwnd(hwnd))?.FindAllBuildCache(TreeScope_Subtree, &self.auto.CreateAndCondition(&any, &self.visible)?, &self.cache)?;
            (0..found.Length()?).map(|i| Ok(describe(&found.GetElement(i)?, 0, 0))).collect()
        }
    }

    /// The top-level window an element is in.
    fn window_of(&self, e: &IUIAutomationElement) -> Option<i64> {
        let mut e = e.clone();
        for _ in 0..100 {
            let h = unsafe { e.CurrentNativeWindowHandle() }.ok()?;
            if !h.is_invalid() { return Some(win::id(win::root(h))); }
            e = unsafe { self.walker.GetParentElement(&e) }.ok()?;
        }
        None
    }

    /// Depth-first, so that the order matches how the window reads. Leaves out the document at `page` and says where it was.
    fn walk(&self, hwnd: i64, end: Instant, page: Option<Rect>) -> Result<(Vec<Row>, usize)> {
        let (mut out, mut place): (Vec<Row>, _) = (vec![], None);
        let root = unsafe { self.auto.ElementFromHandleBuildCache(win::hwnd(hwnd), &self.deep) }?;
        // The flag says whether the children came along with the element.
        let mut stack = vec![(root, true, 0u8, String::new())];
        while let Some((e, cached, depth, parent)) = stack.pop() {
            let d = describe(&e, 0, depth);
            if d.role == "document" && page.is_some_and(|p| { let (x, y) = d.rect.center(); p.contains(x, y) }) { place.get_or_insert(out.len()); continue; }
            let keep = useful(&d, &parent);
            let (next, name) = if keep { (depth.saturating_add(1), d.name.clone()) } else { (depth, parent) };
            // Two levels per call into the other app; one call per element is what made this slow.
            stack.extend(self.children(&e, cached).map(|k| (k, !cached, next, name.clone())));
            if keep && let Ok(runtime_id) = runtime_id(&e) {
                let seen = Seen { thing: Thing::Windows(e), runtime_id, name: d.name.clone() };
                out.push((d, Arc::new(seen)));
            }
            if out.len() >= MAX_ELEMENTS || Instant::now() > end { break; }
        }
        let end = out.len();
        Ok((out, place.unwrap_or(end)))
    }

    /// A click on a label or icon really lands on the control around it, and that is what must be judged.
    fn actionable(&self, e: IUIAutomationElement) -> IUIAutomationElement {
        let mut cur = e.clone();
        for _ in 0..6 {
            if unsafe { cur.CachedControlType() }.is_ok_and(|t| { let r = role(t); control(r) && r != "document" }) { return cur; }
            match unsafe { self.walker.GetParentElementBuildCache(&cur, &self.cache) } { Ok(p) => cur = p, Err(_) => break }
        }
        e
    }

    /// In browsers the text pattern sits on the document above the focused node.
    fn focused_text_pattern(&self) -> Option<IUIAutomationTextPattern> {
        unsafe {
            let mut e = self.auto.GetFocusedElement().ok()?;
            if e.CurrentIsPassword().ok()?.as_bool() { return None; }
            for _ in 0..8 {
                if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) { return Some(p); }
                e = self.walker.GetParentElement(&e).ok()?;
            }
            None
        }
    }

    /// The element as last shown to the caller, only if it is still the same one.
    fn recheck(&self, hwnd: i64, id: u32) -> Result<(IUIAutomationElement, String)> {
        let s = self.book.open().get(&hwnd).and_then(|w| w.told.get(&id)).cloned().ok_or_else(|| anyhow!("unknown element {id}; inspect the window again"))?;
        let Thing::Windows(element) = &s.thing else { bail!("\"{}\" is on a web page", s.name) };
        let now = unsafe { element.CurrentName() }.map(|n| clip(n.to_string(), MAX_VALUE));
        let same = runtime_id(element).is_ok_and(|r| r == s.runtime_id) && now.is_ok_and(|n| n == s.name);
        ensure!(same, "\"{}\" has changed or is gone; inspect the window again", s.name);
        ensure!(unsafe { element.CurrentIsEnabled() }?.as_bool(), "\"{}\" is disabled", s.name);
        Ok((element.clone(), s.name.clone()))
    }

    fn by_hand(e: &IUIAutomationElement, name: String, filled: bool) -> Result<Acted> {
        unsafe {
            let mut p = POINT::default();
            let at = if e.GetClickablePoint(&mut p).is_ok_and(|b| b.as_bool()) { (p.x, p.y) } else {
                let r: Rect = win::rect(e.CurrentBoundingRectangle()?);
                ensure!(r.w > 0 && r.h > 0, "\"{name}\" is not on screen");
                r.center()
            };
            Ok(Acted::ByHand { at, name, filled })
        }
    }

    fn press(&self, e: &IUIAutomationElement, name: String, hwnd: i64, live: &Live) -> Result<Acted> {
        let wait = Duration::from_millis(500);
        // An app that opens a modal dialog may not answer until it closes, so a timeout is not a failure.
        let sent = |r: windows::core::Result<()>, seen: Option<&dyn Fn() -> bool>, verb: &str| -> Result<Acted> {
            match r {
                Ok(()) => Ok(Acted::Done { verified: seen.is_some_and(|f| crate::poll(wait, f)), detail: format!("{verb} \"{name}\"") }),
                Err(x) if x.code().0 as u32 == UIA_E_TIMEOUT => Ok(Acted::Done { verified: false, detail: format!("{verb} \"{name}\"; the app has not answered yet") }),
                Err(x) => Err(x.into()),
            }
        };
        unsafe {
            let kind = role(e.CurrentControlType()?);
            // The dialog for saving a file takes a typed name only when its field loses the focus, which a real click does.
            if kind == "button" && win::class(win::hwnd(hwnd)) == "#32770" { live.check()?; return Self::by_hand(e, name, false); }
            let order: &[u8] = match kind {
                "listitem" | "tabitem" | "radiobutton" | "treeitem" | "dataitem" => b"site",
                "combobox" => b"ei",
                _ => b"ites",
            };
            for p in order {
                match p {
                    b'i' => if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                        live.check()?;
                        // Nothing generic to observe after a press, so it is never reported as verified.
                        return sent(p.Invoke(), None, "Pressed");
                    },
                    b't' => if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                        let before = p.CurrentToggleState()?;
                        live.check()?;
                        return sent(p.Toggle(), Some(&|| p.CurrentToggleState().is_ok_and(|s| s != before)), "Toggled");
                    },
                    b's' => if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
                        live.check()?;
                        return sent(p.Select(), Some(&|| p.CurrentIsSelected().is_ok_and(|b| b.as_bool())), "Selected");
                    },
                    _ => if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) {
                        let before = p.CurrentExpandCollapseState()?;
                        if before != ExpandCollapseState_LeafNode {
                            live.check()?;
                            let r = if before == ExpandCollapseState_Expanded { p.Collapse() } else { p.Expand() };
                            return sent(r, Some(&|| p.CurrentExpandCollapseState().is_ok_and(|s| s != before)), "Opened or closed");
                        }
                    },
                }
            }
        }
        live.check()?;
        Self::by_hand(e, name, false)
    }

    fn set_text(&mut self, hwnd: i64, id: u32, text: &str, live: &Live) -> Result<Acted> {
        let (e, name) = self.recheck(hwnd, id)?;
        let mut filled = false;
        unsafe {
            // The dialog for saving a file shows a name that was set, but saves under the one it had before; only typing counts there.
            let dialog = win::class(win::hwnd(hwnd)) == "#32770";
            if !dialog && let Ok(v) = e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
                ensure!(!v.CurrentIsReadOnly()?.as_bool(), "\"{name}\" is read-only");
                live.check()?;
                if v.SetValue(&BSTR::from(text)).is_ok() {
                    if e.CurrentIsPassword()?.as_bool() { return Ok(Acted::Done { verified: false, detail: format!("Set \"{name}\"") }); }
                    // Drop-down lists in browsers accept a value and ignore it, so they are typed into without a long wait.
                    let patience = if role(e.CurrentControlType()?) == "combobox" { 150 } else { 500 };
                    if crate::poll(Duration::from_millis(patience), || v.CurrentValue().is_ok_and(|now| same_text(&now.to_string(), text))) {
                        // Chromium tells a page nothing when a rich box is set, and a mail or chat page then saves and sends without the text.
                        filled = e.CurrentFrameworkId()? == "Chrome" && e.CurrentAriaProperties()?.to_string().contains("multiline=true");
                        if !filled { return Ok(Acted::Done { verified: true, detail: format!("Set \"{name}\"") }); }
                    }
                }
            }
            live.check()?;
            ensure!(!win::unseen(), "no focus in this test");
            e.SetFocus()?;
        }
        Self::by_hand(&e, name, filled)
    }
}

/// Fields differ in newline style and may add a final one.
pub fn same_text(a: &str, b: &str) -> bool { plain(a).trim_end_matches('\n') == plain(b).trim_end_matches('\n') }
pub fn plain(s: &str) -> String { s.replace("\r\n", "\n").replace('\r', "\n") }

#[cfg(test)]
mod tests {
    use super::*;

    fn el(role: &str, name: &str) -> UiElement { UiElement { role: role.into(), name: name.into(), rect: Rect { x: 0, y: 0, w: 9, h: 9 }, ..Default::default() } }

    #[test]
    fn a_scroll_knows_what_is_missing() {
        // A page of 4426 in a window of 759, as measured: 60 notches of 100 moved it by one screenful.
        let at = |y: f64| Place::new(y / 3667.0 * 100.0, 759.0 / 4426.0 * 100.0, 759.0).unwrap();
        assert!((at(759.0).max - 3667.0).abs() < 0.01 && (at(759.0).at - 759.0).abs() < 0.01);
        assert_eq!(at(759.0).missing(6000.0, 6000.0, 100.0), 30, "to the very end");
        assert_eq!(at(3667.0).missing(6000.0, 6000.0, 100.0), 0);
        assert_eq!(at(759.0).missing(2000.0, 2000.0, 100.0), 12);
        assert_eq!(at(1998.0).missing(2000.0, 2000.0, 100.0), 0);
        assert_eq!(at(2500.0).missing(2000.0, 2000.0, 100.0), 0, "never back");
        assert_eq!(at(2908.0).missing(-2333.0, -6000.0, 100.0), -30);
        assert_eq!(at(0.0).missing(-2333.0, -6000.0, 100.0), 0);
        assert!(Place::new(-1.0, 100.0, 759.0).is_none(), "nothing to scroll");
    }

    #[test]
    fn roles_line_up_with_the_control_type_ids() {
        for (id, r) in [(UIA_ButtonControlTypeId, "button"), (UIA_CheckBoxControlTypeId, "checkbox"), (UIA_EditControlTypeId, "edit"), (UIA_HyperlinkControlTypeId, "hyperlink"),
            (UIA_ListItemControlTypeId, "listitem"), (UIA_MenuItemControlTypeId, "menuitem"), (UIA_TabItemControlTypeId, "tabitem"), (UIA_TextControlTypeId, "text"),
            (UIA_DocumentControlTypeId, "document"), (UIA_SplitButtonControlTypeId, "splitbutton"), (UIA_AppBarControlTypeId, "appbar")] { assert_eq!(role(id), r); }
        assert_eq!(role(UIA_CONTROLTYPE_ID(7)), "custom");
    }

    #[test]
    fn only_useful_elements_are_listed() {
        assert!(useful(&el("button", ""), "") && useful(&el("text", "Hi"), "") && useful(&el("group", "Toolbar"), ""));
        assert!(!useful(&el("pane", " "), "") && !useful(&el("text", "OK"), "OK") && !useful(&UiElement { rect: Rect::default(), ..el("button", "x") }, ""));
    }

    #[test]
    fn text_helpers() {
        assert_eq!(clip("héllo".into(), 2), "hé…");
        assert!(same_text("a\r\nb\r", "a\nb") && !same_text("aa", "a"));
    }

    #[test]
    fn a_page_says_when_there_is_more_below() {
        assert!(more_below(0.0) && more_below(50.0));
        assert!(!more_below(-1.0) && !more_below(100.0) && !more_below(f64::NAN));
    }

    #[test]
    fn ids_stay_with_their_element() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let auto = create().unwrap();
        let root = unsafe { auto.GetRootElement() }.unwrap();
        let rows = |v: &[i32]| v.iter().map(|r| (el("button", "x"), Arc::new(Seen { thing: Thing::Windows(root.clone()), runtime_id: vec![*r], name: "x".into() }))).collect::<Vec<Row>>();
        let ids = |b: &Book, v| { let mut r = rows(v); b.number(1, &mut r); r.iter().map(|e| e.0.id).collect::<Vec<_>>() };
        let b = Book::default();
        assert_eq!(ids(&b, &[10, 11, 12]), [1, 2, 3]);
        assert_eq!(ids(&b, &[12, 13, 10]), [3, 4, 1], "no number is used twice");
        assert_eq!(ids(&b, &[13, 13]), [4, 5], "a shared identity gets a number of its own");
        assert_eq!(ids(&b, &[11]), [2]);
    }

    #[test]
    fn workers_started_together_all_work() {
        for _ in 0..30 {
            let all: Vec<_> = (0..2).map(|_| Uia::new(Book::default())).collect();
            for u in all { assert_eq!(u.call(Duration::from_secs(5), |_| Ok(1)).unwrap(), 1); }
        }
    }

    #[test]
    fn a_hung_worker_is_replaced() {
        let u = Uia::new(Book::default());
        assert!(u.call(Duration::from_millis(80), |_| { std::thread::sleep(Duration::from_secs(1)); Ok(()) }).is_err());
        assert_eq!(u.call(Duration::from_secs(5), |_| Ok(7)).unwrap(), 7);
        assert!(u.call(Duration::from_secs(5), |_| -> Result<()> { panic!("test") }).is_err());
        assert_eq!(u.call(Duration::from_secs(5), |_| Ok(8)).unwrap(), 8);
    }
}
