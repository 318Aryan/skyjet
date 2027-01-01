use crate::{Action, Permit};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }

impl Rect {
    pub fn center(&self) -> (i32, i32) { (self.x + self.w / 2, self.y + self.h / 2) }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub hwnd: i64,
    pub title: String,
    /// Lower-case executable file name without extension, e.g. `chrome`.
    pub app: String,
    pub pid: u32,
    pub rect: Rect,
    pub minimized: bool,
    pub foreground: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AppEntry {
    /// Shell-launchable id (AppUserModelID or shortcut path).
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DesktopContext {
    /// Z-order, front first. Skyjet's own windows are excluded.
    pub windows: Vec<WindowInfo>,
}

impl DesktopContext {
    pub fn foreground(&self) -> Option<&WindowInfo> { self.windows.iter().find(|w| w.foreground) }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UiElement {
    pub id: u32,
    pub depth: u8,
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    pub rect: Rect,
    pub enabled: bool,
    pub focused: bool,
    pub is_password: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Monitor { pub index: u32, pub rect: Rect, pub scale: f32, pub primary: bool }

/// `screen = origin + image_px * scale`
#[derive(Clone, Debug)]
pub struct Screenshot { pub jpeg: Vec<u8>, pub width: u32, pub height: u32, pub origin: (i32, i32), pub scale: f32 }

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShotTarget { Monitor { index: u32 }, Window { hwnd: i64 } }

/// What is different on the desktop since an earlier version of it.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Changes {
    /// Pass this as `since` next time.
    pub version: u64,
    /// Windows that opened, or changed their title, position or state.
    pub windows: Vec<WindowInfo>,
    pub closed: Vec<i64>,
    /// The window in front, unless its app is private.
    pub front: Option<i64>,
    /// `added` lists every element of the front window, which is another one than before or changed too much to compare.
    pub fresh: bool,
    pub added: Vec<UiElement>,
    /// Another name, value, state or focus. Elements that only moved are not listed.
    pub changed: Vec<UiElement>,
    pub removed: Vec<u32>,
    /// Everything in the front window now. Actions check their element ids against this list, so it replaces the one
    /// kept from an earlier `inspect` or `changes`.
    #[serde(skip)]
    pub elements: Vec<UiElement>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Outcome {
    /// True only when the expected state change was observed, not merely dispatched.
    pub verified: bool,
    pub detail: String,
    /// Structured payload, e.g. file-search hits.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub data: serde_json::Value,
}

/// The search field of the site that a browser window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchField {
    pub address: String,
    /// Its number in `inspect`, if it was brought into view.
    pub element: u32,
    /// It is a button that only brings the field out.
    pub opens: bool,
}

/// A tab of a browser window. Title and address were written by the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenTab { pub hwnd: i64, pub title: String, pub address: String, pub active: bool }

/// The computer. Implemented by `skyfall-win`; faked in runtime tests.
/// Every method is synchronous and is called from a worker thread.
pub trait Desktop: Send + Sync {
    fn context(&self) -> DesktopContext;
    fn apps(&self) -> Arc<Vec<AppEntry>>;
    /// Must call `permit.check()` immediately before every input event or state change.
    fn execute(&self, action: &Action, permit: &Permit) -> Result<Outcome>;
    /// Opens a link in the tab in front, whatever site that shows. None if that would end something or is not possible: then it opens as usual.
    fn open_here(&self, _url: &str, _permit: &Permit) -> Result<Option<Outcome>> { Ok(None) }
    fn inspect(&self, hwnd: i64) -> Result<Vec<UiElement>>;
    fn element_at(&self, x: i32, y: i32) -> Result<Option<UiElement>>;
    fn focused_element(&self) -> Result<Option<UiElement>>;
    fn selected_text(&self) -> Result<Option<String>>;
    fn monitors(&self) -> Vec<Monitor>;
    /// `excluded` are lower-case app names whose windows must be blacked out.
    fn screenshot(&self, target: ShotTarget, max_edge: u32, excluded: &[String]) -> Result<Screenshot>;
    /// Like `screenshot`, with a stamp of what it shows. No picture if that is still what `last` stamped.
    fn screenshot_since(&self, target: ShotTarget, max_edge: u32, excluded: &[String], last: u64) -> Result<(u64, Option<Screenshot>)> {
        let _ = last;
        Ok((0, Some(self.screenshot(target, max_edge, excluded)?)))
    }
    /// The whole text of the page or document in this window, also what is not in view.
    fn page_text(&self, _hwnd: i64) -> Result<String> { anyhow::bail!("its text cannot be read") }
    /// The same with the address behind each link, if the browser's extension tells it.
    fn linked_text(&self, _hwnd: i64) -> Option<String> { None }
    /// The number of the page in this window, if the last action brought it and it is known to be there completely.
    fn loaded(&self, _hwnd: i64) -> Option<u32> { None }
    /// Name and address of every link of the page in this browser window, also of those that are not in view.
    fn links(&self, _hwnd: i64) -> Result<Vec<(String, String)>> { Ok(vec![]) }
    /// Where this browser window's page is searched, if that is known at once and for sure. `show` brings it into view.
    fn search_field(&self, _hwnd: i64, _show: bool) -> Option<SearchField> { None }
    /// Tabs of browsers that tell them, used last first. `FocusWindow` with the title of one shows it.
    fn tabs(&self) -> Vec<OpenTab> { vec![] }
    /// Saves `target`, or the part of it inside `area`, as a file and names its path. 0 seconds is a still picture.
    /// Ends as soon as the permit is cancelled, and then leaves no file. A pause or a takeover does not end it.
    fn record(&self, target: ShotTarget, area: Option<Rect>, seconds: u32, excluded: &[String], permit: &Permit) -> Result<Outcome> {
        let _ = (target, area, seconds, excluded, permit);
        anyhow::bail!("this desktop cannot record")
    }
    /// One still picture from the camera, which is on only during this call. A cancelled permit closes it at once.
    fn photo(&self, max_edge: u32, permit: &Permit) -> Result<Screenshot> {
        let _ = (max_edge, permit);
        anyhow::bail!("this desktop has no camera")
    }
    /// What changed since a version returned earlier; 0 gives everything. Waits up to `wait` for something to change.
    /// `private` are app names that are left out and never read.
    fn changes(&self, since: u64, private: &[String], wait: Duration) -> Result<Changes> {
        let _ = (since, private, wait);
        anyhow::bail!("this desktop does not track changes")
    }
    /// Release every mouse button and key Skyjet is holding. Must never block.
    fn release_inputs(&self);
}
