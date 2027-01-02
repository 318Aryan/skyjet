//! Windows and their contents through the Accessibility API.
use anyhow::{Result, anyhow, bail, ensure};
use objc2_application_services::{AXCopyMultipleAttributeOptions, AXError, AXIsProcessTrusted, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{CFArray, CFBoolean, CFNumber, CFRange, CFRetained, CFString, CFType, CFURL, CGPoint, CGRect, CGSize};
use crate::web::{self, Piece, Whole};
use skyfall_core::{Permit, Rect, UiElement, lock};
use std::{collections::HashMap, hash::{Hash, Hasher}, ptr::NonNull, sync::{Arc, Mutex, Once}, time::{Duration, Instant}};

/// An element of some app. macOS answers questions about it from any thread.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Ax(CFRetained<AXUIElement>);
unsafe impl Send for Ax {}
unsafe impl Sync for Ax {}

/// What a row stands for: an element that macOS describes, or one of a page that the browser extension told of.
#[derive(Clone)]
pub enum Thing { App(Ax), Page(web::Ref) }
impl PartialEq for Thing {
    fn eq(&self, other: &Self) -> bool { match (self, other) { (Self::App(a), Self::App(b)) => a == b, (Self::Page(a), Self::Page(b)) => a.identity() == b.identity(), _ => false } }
}
impl Eq for Thing {}
impl Hash for Thing { fn hash<H: Hasher>(&self, h: &mut H) { match self { Self::App(a) => a.hash(h), Self::Page(r) => r.identity().hash(h) } } }

/// How long an app may take for one answer.
const PATIENCE: f32 = 1.0;
/// One window is read for this long at most, and no further than this many elements.
const READING: Duration = Duration::from_secs(3);
const MOST: usize = 1500;

pub fn allowed() -> Result<()> {
    ensure!(unsafe { AXIsProcessTrusted() }, "macOS does not let Skyjet use other apps yet. Allow Skyjet in System Settings, Privacy & Security, Accessibility");
    Ok(())
}

fn text(v: &CFType) -> Option<String> {
    if let Some(s) = v.downcast_ref::<CFString>() { return Some(s.to_string()); }
    if let Some(u) = v.downcast_ref::<CFURL>() { return Some(u.string().to_string()); }
    let n = v.downcast_ref::<CFNumber>()?;
    let f = n.as_f64()?;
    Some(if f.fract() == 0.0 { format!("{f:.0}") } else { f.to_string() })
}
fn yes(v: &CFType) -> bool { v.downcast_ref::<CFBoolean>().is_some_and(CFBoolean::as_bool) }
fn elements(v: &CFType) -> Vec<Ax> {
    let Some(a) = v.downcast_ref::<CFArray>() else { return vec![] };
    // An array of the Accessibility API holds only Core Foundation objects.
    unsafe { a.cast_unchecked::<CFType>() }.iter().filter_map(|e| e.downcast::<AXUIElement>().ok().map(Ax)).collect()
}
fn of_kind<T: Default>(v: Option<&CFType>, kind: AXValueType) -> Option<T> {
    let (v, mut out) = (v?.downcast_ref::<AXValue>()?, T::default());
    unsafe { v.value(kind, NonNull::from(&mut out).cast()) }.then_some(out)
}
fn frame_of(position: Option<&CFType>, size: Option<&CFType>) -> Option<CGRect> {
    Some(CGRect { origin: of_kind::<CGPoint>(position, AXValueType::CGPoint)?, size: of_kind::<CGSize>(size, AXValueType::CGSize)? })
}
pub fn to_rect(r: CGRect) -> Rect { crate::pixels(r.origin.x, r.origin.y, r.size.width, r.size.height) }

/// Beside `CFRange` only because that has no default.
#[repr(transparent)]
struct Span(CFRange);
impl Default for Span { fn default() -> Self { Self(CFRange { location: 0, length: 0 }) } }

impl Ax {
    fn system() -> Self {
        static PATIENT: Once = Once::new();
        let s = unsafe { AXUIElement::new_system_wide() };
        // Set on this one it holds for every element.
        PATIENT.call_once(|| { let _ = unsafe { s.set_messaging_timeout(PATIENCE) }; });
        Self(s)
    }
    pub fn element(&self) -> &AXUIElement { &self.0 }
    pub fn app(pid: i32) -> Self { Self::system(); Self(unsafe { AXUIElement::new_application(pid) }) }
    /// The app that has the keyboard.
    pub fn front_app() -> Option<Self> { Self::system().child("AXFocusedApplication") }

    fn attr(&self, name: &'static str) -> Option<CFRetained<CFType>> {
        let mut v = std::ptr::null();
        let r = unsafe { self.0.copy_attribute_value(&CFString::from_static_str(name), NonNull::from(&mut v)) };
        if r != AXError::Success { return None; }
        NonNull::new(v.cast_mut()).map(|v| unsafe { CFRetained::from_raw(v) })
    }
    pub fn text(&self, name: &'static str) -> Option<String> { text(&*self.attr(name)?).filter(|t| !t.trim().is_empty()) }
    pub fn is(&self, name: &'static str) -> bool { self.attr(name).is_some_and(|v| yes(&v)) }
    pub fn child(&self, name: &'static str) -> Option<Ax> { self.attr(name)?.downcast::<AXUIElement>().ok().map(Ax) }
    pub fn children(&self, name: &'static str) -> Vec<Ax> { self.attr(name).map_or(vec![], |v| elements(&v)) }
    pub fn frame(&self) -> Option<CGRect> { frame_of(self.attr("AXPosition").as_deref(), self.attr("AXSize").as_deref()) }
    pub fn pid(&self) -> i32 { let mut p = 0; let _ = unsafe { self.0.pid(NonNull::from(&mut p)) }; p }
    fn many(&self, names: &CFArray<CFString>) -> Vec<Option<CFRetained<CFType>>> {
        let mut v = std::ptr::null();
        let r = unsafe { self.0.copy_multiple_attribute_values(names.as_ref(), AXCopyMultipleAttributeOptions(0), NonNull::from(&mut v)) };
        let Some(v) = NonNull::new(v.cast_mut()).filter(|_| r == AXError::Success) else { return vec![] };
        // What an element does not have comes as an error value, which fits no kind asked for.
        let all = unsafe { CFRetained::<CFArray>::from_raw(v) };
        unsafe { all.cast_unchecked::<CFType>() }.iter().map(Some).collect()
    }

    pub fn settable(&self, name: &'static str) -> bool {
        let mut yes = 0;
        unsafe { self.0.is_attribute_settable(&CFString::from_static_str(name), NonNull::from(&mut yes)) == AXError::Success && yes != 0 }
    }
    fn set(&self, name: &'static str, v: &CFType) -> Result<()> {
        match unsafe { self.0.set_attribute_value(&CFString::from_static_str(name), v) } { AXError::Success => Ok(()), e => bail!("the app refused it ({})", e.0) }
    }
    pub fn set_bool(&self, name: &'static str, on: bool) -> Result<()> { self.set(name, CFBoolean::new(on)) }
    /// All of what it holds, also if that is nothing, as macOS counts it.
    pub fn content(&self) -> Option<Vec<u16>> { Some(self.attr("AXValue")?.downcast_ref::<CFString>()?.to_string().encode_utf16().collect()) }
    /// Where the selection, or else the cursor, begins and how long it is.
    pub fn selection(&self) -> Option<(usize, usize)> { let r = of_kind::<Span>(self.attr("AXSelectedTextRange").as_deref(), AXValueType::CFRange)?; Some((r.0.location.try_into().ok()?, r.0.length.try_into().ok()?)) }
    pub fn select(&self, from: usize, n: usize) -> Result<()> {
        let r = CFRange { location: from as _, length: n as _ };
        self.set("AXSelectedTextRange", &*unsafe { AXValue::new(AXValueType::CFRange, NonNull::from(&r).cast()) }.ok_or_else(|| anyhow!("no range"))?)
    }
    pub fn replace_selection(&self, text: &str) -> Result<()> { self.set("AXSelectedText", &CFString::from_str(text)) }
    pub fn set_text(&self, text: &str) -> Result<()> { self.set("AXValue", &CFString::from_str(text)) }
    pub fn set_frame(&self, r: CGRect) -> Result<()> {
        let size = unsafe { AXValue::new(AXValueType::CGSize, NonNull::from(&r.size).cast()) }.ok_or_else(|| anyhow!("no size"))?;
        let at = unsafe { AXValue::new(AXValueType::CGPoint, NonNull::from(&r.origin).cast()) }.ok_or_else(|| anyhow!("no position"))?;
        let near = |a: f64, b: f64| (a - b).abs() < 2.0;
        // Again until it holds: while a window still moves, macOS drops the next order without an error, and place and size limit each other.
        let mut seen = false;
        for _ in 0..15 {
            // A busy app may leave one question without an answer.
            let Some(now) = self.frame() else { std::thread::sleep(Duration::from_millis(100)); continue };
            seen = true;
            let (there, big) = (near(now.origin.x, r.origin.x) && near(now.origin.y, r.origin.y), near(now.size.width, r.size.width) && near(now.size.height, r.size.height));
            if there && big { break; }
            if !there { self.set("AXPosition", &at)?; } else { self.set("AXSize", &size)?; }
            std::thread::sleep(Duration::from_millis(100));
        }
        ensure!(seen, "the window is gone");
        Ok(())
    }
    fn actions(&self) -> Vec<String> {
        let mut v = std::ptr::null();
        let r = unsafe { self.0.copy_action_names(NonNull::from(&mut v)) };
        let Some(v) = NonNull::new(v.cast_mut()).filter(|_| r == AXError::Success) else { return vec![] };
        let all = unsafe { CFRetained::<CFArray>::from_raw(v) };
        unsafe { all.cast_unchecked::<CFString>() }.iter().map(|s| s.to_string()).collect()
    }
    pub fn act(&self, action: &'static str) -> Result<()> {
        match unsafe { self.0.perform_action(&CFString::from_static_str(action)) } {
            // It opened a dialog, for example, and answers only when that is closed.
            AXError::Success | AXError::CannotComplete => Ok(()),
            e => bail!("the app refused it ({})", e.0),
        }
    }
    pub fn secure(&self) -> bool { self.text("AXSubrole").is_some_and(|s| s == "AXSecureTextField") }
}

/// The names of Windows, which the rest of Skyjet judges by.
fn role(role: &str, subrole: &str, editor: bool) -> &'static str {
    match (role, subrole) {
        (_, "AXSearchField" | "AXSecureTextField") | ("AXTextField", _) => "edit",
        ("AXTextArea", _) => if editor { "document" } else { "edit" },
        (_, "AXTabButton") => "tabitem",
        ("AXButton" | "AXMenuButton" | "AXDisclosureTriangle" | "AXPopUpButton" | "AXColorWell", _) => "button",
        ("AXLink", _) => "hyperlink", ("AXComboBox", _) => "combobox", ("AXCheckBox" | "AXSwitch", _) => "checkbox", ("AXRadioButton", _) => "radiobutton",
        ("AXMenuItem" | "AXMenuBarItem", _) => "menuitem", ("AXSlider", _) => "slider", ("AXIncrementor" | "AXStepper", _) => "spinner", ("AXScrollBar", _) => "scrollbar",
        ("AXRow" | "AXCell" | "AXOutlineRow", _) => "dataitem", ("AXWebArea", _) => "document", ("AXStaticText" | "AXHeading", _) => "text", ("AXImage", _) => "image",
        ("AXWindow" | "AXSheet" | "AXDrawer", _) => "window", ("AXGroup" | "AXList" | "AXTable" | "AXOutline" | "AXMenu" | "AXToolbar" | "AXTabGroup" | "AXRadioGroup", _) => "group",
        _ => "pane",
    }
}
/// Only holds others together, unless it has a name.
fn frame_only(role: &str) -> bool { matches!(role, "group" | "pane" | "dataitem" | "image" | "scrollbar") }

const ASKED: [&str; 13] = ["AXRole", "AXSubrole", "AXTitle", "AXDescription", "AXValue", "AXPlaceholderValue", "AXHelp", "AXEnabled", "AXFocused", "AXPosition", "AXSize", "AXChildren", "AXTitleUIElement"];
fn asked() -> CFRetained<CFArray<CFString>> { CFArray::from_retained_objects(&ASKED.map(CFString::from_static_str)) }

/// What an element says about itself, and what is in it.
fn describe(e: &Ax, names: &CFArray<CFString>, depth: u8, editor: bool) -> Option<(UiElement, Option<CGRect>, Vec<Ax>)> {
    let v = e.many(names);
    if v.len() != ASKED.len() { return None; }
    let (at, words) = (|i: usize| v[i].as_deref(), |i: usize| v[i].as_deref().and_then(text).map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()));
    let (raw, sub) = (words(0)?, words(1).unwrap_or_default());
    let (role, is_password) = (role(&raw, &sub, editor), sub == "AXSecureTextField");
    let value = if is_password { None } else { words(4) };
    let is_text = role == "text";
    let mut name = words(2).or_else(|| words(3));
    if is_text { name = name.or_else(|| value.clone()); }
    if name.is_none() && matches!(role, "edit" | "combobox" | "checkbox" | "radiobutton" | "slider") {
        name = at(12).and_then(|t| t.downcast_ref::<AXUIElement>()).map(|t| Ax(t.into())).and_then(|t| t.text("AXValue").or_else(|| t.text("AXTitle")));
    }
    let value = match role { "checkbox" | "radiobutton" => value.map(|v| if v == "0" { "off" } else { "on" }.into()), "text" | "tabitem" => None, _ => value };
    // A pop-up button shows what is chosen.
    if name.is_none() && role == "button" { name = value.clone(); }
    let rect = frame_of(at(9), at(10));
    let row = UiElement { id: 0, depth, role: role.into(), name: name.or_else(|| words(5)).or_else(|| words(6)).unwrap_or_default(), value, rect: rect.map(to_rect).unwrap_or_default(), enabled: at(7).is_none_or(yes) || at(7).is_some_and(|v| v.downcast_ref::<CFBoolean>().is_none()), focused: at(8).is_some_and(yes), is_password };
    Some((row, rect, at(11).map_or(vec![], elements)))
}

fn apart(a: CGRect, b: CGRect) -> bool {
    a.origin.x + a.size.width <= b.origin.x || b.origin.x + b.size.width <= a.origin.x || a.origin.y + a.size.height <= b.origin.y || b.origin.y + b.size.height <= a.origin.y
}

/// Apps drawn by Chromium describe their page only once they are asked to.
fn wake(window: &Ax) -> Ax {
    let app = Ax::app(window.pid());
    for wish in ["AXManualAccessibility", "AXEnhancedUserInterface"] { if !app.is(wish) { let _ = app.set_bool(wish, true); } }
    app
}

/// What is in view in this window, in reading order, and the menus of its app.
/// shortcut: what does not fit into `MOST` or `READING` is missing; read big pages through their own search when that is not enough.
pub fn read(window: &Ax, editor: bool, limit: Duration) -> Vec<(UiElement, Thing)> { around(window, editor, limit, None).0 }
/// The same without the page at this place, and where among the rows that belongs.
pub fn around(window: &Ax, editor: bool, limit: Duration, page: Option<Rect>) -> (Vec<(UiElement, Thing)>, Option<usize>) {
    let (names, until, view) = (asked(), Instant::now() + limit.min(READING), window.frame());
    let (mut out, mut place) = (vec![], None);
    let app = wake(window);
    let mut todo = vec![(window.clone(), 0u8, true)];
    while let Some((e, depth, clipped)) = todo.pop() {
        if out.len() >= MOST || Instant::now() > until { tracing::info!(elements = out.len(), "the window has more than was read"); break; }
        let Some((row, rect, inside)) = describe(&e, &names, depth, editor) else { continue };
        if clipped && let (Some(r), Some(v)) = (rect, view) && r.size.width > 0.0 && r.size.height > 0.0 && apart(r, v) { continue; }
        if row.role == "document" && Some(row.rect) == page { place = Some(out.len()); continue; }
        let known = !frame_only(&row.role) || !row.name.is_empty();
        // A closed menu lists everything it would show.
        if row.role != "menuitem" || row.focused { todo.extend(inside.into_iter().rev().map(|c| (c, depth.saturating_add(u8::from(known)), clipped))); }
        if known { out.push((row, Thing::App(e))); }
    }
    if let Some(bar) = app.child("AXMenuBar") {
        for item in bar.children("AXChildren") {
            let open = item.is("AXSelected");
            let Some((row, ..)) = describe(&item, &names, 1, editor) else { continue };
            out.push((row, Thing::App(item.clone())));
            if !open { continue; }
            for menu in item.children("AXChildren") { for i in menu.children("AXChildren") { if let Some((row, ..)) = describe(&i, &names, 2, editor).filter(|d| !d.0.name.is_empty()) { out.push((row, Thing::App(i))); } } }
        }
    }
    (out, place)
}

pub fn one(e: &Ax, editor: bool) -> Option<UiElement> { describe(e, &asked(), 0, editor).map(|d| d.0) }
pub fn at(pid: i32, x: f64, y: f64) -> Option<Ax> {
    let mut e = std::ptr::null();
    let r = unsafe { Ax::app(pid).0.copy_element_at_position(x as f32, y as f32, NonNull::from(&mut e)) };
    NonNull::new(e.cast_mut()).filter(|_| r == AXError::Success).map(|e| Ax(unsafe { CFRetained::from_raw(e) }))
}
/// What has the keyboard, unless that is Skyjet itself.
pub fn focused() -> Option<Ax> { Ax::system().child("AXFocusedUIElement").or_else(|| Ax::front_app()?.child("AXFocusedUIElement")).filter(|e| e.pid() != std::process::id() as i32) }
pub fn in_password_field() -> bool { focused().is_some_and(|e| e.secure()) }
/// Text of the focused field, never of one for passwords.
pub fn focused_text() -> Option<String> { let e = focused()?; if e.secure() { None } else { e.text("AXValue") } }
pub fn selected_text() -> Option<String> { let e = focused()?; if e.secure() { None } else { e.text("AXSelectedText") } }

/// Numbers for elements. The same element keeps its number, and a number is never given twice.
#[derive(Default)]
struct Ids { last: u32, of: HashMap<Thing, u32>, told: HashMap<u32, Entry> }
#[derive(Clone, Default)]
pub struct Book(Arc<Mutex<Ids>>);
/// More than any window has; then those that are not shown to anyone are forgotten.
const KNOWN: usize = 20_000;
#[derive(Clone)]
struct Entry { window: i64, e: Thing, role: String, name: String }

impl Book {
    pub fn number(&self, _window: i64, rows: &mut [(UiElement, Thing)]) {
        let mut b = lock(&self.0);
        let Ids { last, of, told } = &mut *b;
        if of.len() > KNOWN { of.retain(|_, id| told.contains_key(id)); }
        for (row, e) in rows { row.id = *of.entry(e.clone()).or_insert_with(|| { *last += 1; *last }); }
    }
    /// Records what the caller is shown. Only that can be acted on, and only while it still has the name it was shown with.
    pub fn tell(&self, window: i64, rows: &[(UiElement, Thing)]) -> Vec<UiElement> {
        let told = &mut lock(&self.0).told;
        told.retain(|_, e| e.window != window);
        told.extend(rows.iter().map(|(row, e)| (row.id, Entry { window, e: e.clone(), role: row.role.clone(), name: row.name.clone() })));
        rows.iter().map(|r| r.0.clone()).collect()
    }
    /// The element of a page that the browser extension told of, and its name.
    pub fn on_page(&self, window: i64, id: u32) -> Option<(web::Ref, String)> {
        match lock(&self.0).told.get(&id).filter(|e| e.window == window)? { Entry { e: Thing::Page(r), name, .. } => Some((r.clone(), name.clone())), _ => None }
    }
    /// The element, if it is still what was told.
    fn get(&self, window: i64, id: u32, editor: bool) -> Result<(Ax, UiElement)> {
        let entry = lock(&self.0).told.get(&id).filter(|e| e.window == window).cloned().ok_or_else(|| anyhow!("no element {id} in that window; inspect it again"))?;
        let Thing::App(e) = entry.e else { bail!("\"{}\" belongs to a page", entry.name) };
        let now = one(&e, editor).filter(|n| n.role == entry.role && n.name == entry.name).ok_or_else(|| anyhow!("\"{}\" is not there any more; inspect the window again", entry.name))?;
        ensure!(!now.is_password, "Skyjet never types into or operates password fields");
        ensure!(now.enabled, "\"{}\" is switched off", now.name);
        Ok((e, now))
    }

    /// Presses it. `Err` of the inner result: it takes only the mouse, at this place.
    pub fn press(&self, window: i64, id: u32, editor: bool, permit: &Permit) -> Result<Result<(bool, String), Rect>> {
        let (e, was) = self.get(window, id, editor)?;
        let done = |ok| Ok(Ok((ok, format!("Used \"{}\"", was.name))));
        permit.check()?;
        if matches!(was.role.as_str(), "edit" | "document") && e.settable("AXFocused") {
            e.set_bool("AXFocused", true)?;
            return done(crate::poll(Duration::from_millis(500), || e.is("AXFocused")));
        }
        let can = e.actions();
        let Some(action) = ["AXPress", "AXPick", "AXOpen"].into_iter().find(|a| can.iter().any(|c| c == a)) else { return Ok(Err(was.rect)) };
        e.act(action)?;
        done(was.value.is_some() && crate::poll(Duration::from_millis(500), || one(&e, editor).is_some_and(|n| n.value != was.value)))
    }

    /// Puts the text in at once. False: it did not stay there, and the field has the keyboard for typing it.
    pub fn fill(&self, window: i64, id: u32, editor: bool, text: &str, permit: &Permit) -> Result<(bool, String)> {
        let (e, was) = self.get(window, id, editor)?;
        ensure!(matches!(was.role.as_str(), "edit" | "combobox" | "document" | "spinner"), "\"{}\" takes no text", was.name);
        permit.check()?;
        let holds = || e.text("AXValue").unwrap_or_default().trim() == text.trim();
        if e.settable("AXValue") && e.set_text(text).is_ok() && crate::poll(Duration::from_millis(500), holds) { return Ok((true, was.name)); }
        let _ = e.set_bool("AXFocused", true);
        ensure!(crate::poll(Duration::from_millis(500), || e.is("AXFocused")), "\"{}\" did not accept the keyboard focus", was.name);
        Ok((false, was.name))
    }
    pub fn holds(&self, window: i64, id: u32, text: &str) -> bool {
        let entry = lock(&self.0).told.get(&id).filter(|e| e.window == window).cloned();
        matches!(entry, Some(Entry { e: Thing::App(e), .. }) if !e.secure() && e.text("AXValue").unwrap_or_default().trim() == text.trim())
    }
}

/// The page in a browser window. Chromium has it only a moment after it was asked for the first time.
pub fn page(window: &Ax) -> Option<Ax> {
    wake(window);
    let late = crate::web_os::BROWSERS.contains(&crate::win::app_of(window.pid()).as_str());
    let until = Instant::now() + Duration::from_millis(if late { 1500 } else { 700 });
    loop {
        let mut todo = std::collections::VecDeque::from([window.clone()]);
        while let Some(e) = todo.pop_front() {
            if Instant::now() > until { return None; }
            if e.text("AXRole").as_deref() == Some("AXWebArea") { return Some(e); }
            todo.extend(e.children("AXChildren"));
        }
        if !late { return None; }
        std::thread::sleep(Duration::from_millis(50));
    }
}
/// The address of the page in a browser window, from the page itself.
pub fn page_address(window: &Ax) -> Option<String> { page(window)?.text("AXURL") }
/// Whether the keyboard is in a field of the browser itself, as after its key for the address bar, and not in one of the page.
pub fn in_address_bar() -> bool {
    let Some(e) = focused().filter(|e| matches!(e.text("AXRole").as_deref(), Some("AXTextField" | "AXComboBox"))) else { return false };
    !std::iter::successors(e.child("AXParent"), |e| e.child("AXParent")).take(60).any(|e| e.text("AXRole").as_deref() == Some("AXWebArea"))
}

/// A tab of a browser window as macOS describes it. Its address is known only while it is shown.
pub struct Tab { pub e: Ax, pub title: String, pub active: bool }
pub fn tabs(window: &Ax) -> Vec<Tab> {
    let (mut todo, mut out, until) = (vec![window.clone()], vec![], Instant::now() + Duration::from_millis(700));
    while let Some(e) = todo.pop() {
        if Instant::now() > until { break; }
        if e.text("AXSubrole").as_deref() == Some("AXTabButton") {
            if let Some(title) = e.text("AXTitle").or_else(|| e.text("AXDescription")) { out.push(Tab { active: e.text("AXValue").as_deref() == Some("1") || e.is("AXValue"), e, title }); }
        } else if e.text("AXRole").as_deref() != Some("AXWebArea") { todo.extend(e.children("AXChildren").into_iter().rev()); }
    }
    out
}

/// Everything that the page in this window says, or the window itself if it has no page, wherever it is scrolled to.
pub fn whole(window: &Ax, editor: bool) -> Whole {
    enum Step { Read(Ax), Say(&'static str), Link { to: String, name: String, from: usize } }
    let (names, until) = (asked(), Instant::now() + Duration::from_secs(4));
    let (mut out, mut todo) = (vec![], vec![Step::Read(page(window).unwrap_or_else(|| window.clone()))]);
    let line = |out: &mut Vec<Piece>| if !matches!(out.last(), None | Some(Piece::Text(_))) || matches!(out.last(), Some(Piece::Text(t)) if !t.ends_with('\n')) { out.push(Piece::Text("\n".into())); };
    while let Some(step) = todo.pop() {
        let e = match step {
            Step::Read(e) => e,
            Step::Say(t) => { if t == "\n" { line(&mut out); } else { out.push(Piece::Text(t.into())); } continue }
            Step::Link { to, name, from } => {
                let said = || out[from..].iter().filter_map(|p| match p { Piece::Text(t) => Some(t.trim()), _ => None }).collect::<Vec<_>>().join(" ").trim().to_owned();
                let link = if name.is_empty() { said() } else { name };
                out.push(Piece::Link { link, to });
                continue
            }
        };
        if Instant::now() > until { line(&mut out); out.push(Piece::Text("(there is more, which was not read in time)".into())); break; }
        let Some((row, _, inside)) = describe(&e, &names, 0, editor) else { continue };
        let mut enter = |last: Option<Step>| { todo.extend(last); todo.extend(inside.iter().cloned().rev().map(Step::Read)); };
        match row.role.as_str() {
            "document" if editor => out.push(Piece::Text(row.value.unwrap_or_default())),
            "edit" | "combobox" | "spinner" => out.push(Piece::Field { field: row.name, value: row.value.unwrap_or_default(), secret: row.is_password }),
            "text" if inside.is_empty() => out.push(Piece::Text(format!("{} ", row.name))),
            "hyperlink" => { let (to, from) = (e.text("AXURL").unwrap_or_default(), out.len()); if inside.is_empty() { out.push(Piece::Text(format!("{} ", row.name))); } enter(Some(Step::Link { to, name: row.name, from })) }
            "button" | "checkbox" | "radiobutton" | "menuitem" | "tabitem" => out.push(Piece::Text(format!("{} ", row.name))),
            "image" | "scrollbar" | "slider" => {}
            "dataitem" if e.text("AXRole").as_deref() == Some("AXCell") => enter(Some(Step::Say("| "))),
            _ => { line(&mut out); enter(Some(Step::Say("\n"))) }
        }
    }
    Whole(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roles_have_the_names_that_are_judged() {
        assert_eq!(role("AXTextField", "AXSecureTextField", false), "edit");
        assert_eq!((role("AXTextArea", "", true), role("AXTextArea", "", false)), ("document", "edit"));
        assert_eq!((role("AXRadioButton", "AXTabButton", false), role("AXWebArea", "", false), role("AXUnknown", "", false)), ("tabitem", "document", "pane"));
    }
    #[test]
    fn an_element_keeps_its_number_and_an_unknown_one_is_refused() {
        let (b, e) = (Book::default(), Thing::App(Ax::app(1)));
        let row = || UiElement { role: "button".into(), name: "Go".into(), ..Default::default() };
        let tell = |mut v: Vec<_>| { b.number(7, &mut v); b.tell(7, &v).iter().map(|r| r.id).collect::<Vec<_>>() };
        assert_eq!((tell(vec![(row(), e.clone())]), tell(vec![(row(), e.clone()), (row(), Thing::App(Ax::app(2)))])), (vec![1], vec![1, 2]));
        tell(vec![]);
        assert!(b.get(7, 1, false).is_err());
        assert_eq!(tell(vec![(row(), Thing::App(Ax::app(3))), (row(), e)]), [3, 1]);
    }
}
