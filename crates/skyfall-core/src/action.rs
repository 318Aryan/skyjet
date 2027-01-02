use crate::Rect;
use serde::{Deserialize, Serialize};

/// The longest recording in seconds, and the most the AI may record for one request.
pub const MAX_RECORDING: u32 = 60;

/// Everything Skyjet can do to the computer. There is deliberately no "run a shell command" variant.
/// Coordinates are physical pixels on the virtual desktop, so they may be negative.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    OpenUrl { url: String },
    /// `app_id` is an `AppEntry::id` from the registry, never free text.
    LaunchApp { app_id: String, name: String },
    OpenPath { path: String },
    SearchFiles { query: String },
    FocusWindow { hwnd: i64, title: String },
    PreviousWindow,
    /// `hwnd: None` means the foreground window.
    Window { op: WindowOp, hwnd: Option<i64> },
    Volume { op: VolumeOp },
    /// Of the built-in screen. Mute and the like mean nothing here.
    Brightness { op: VolumeOp },
    Media { op: MediaOp },
    /// Key names, modifiers first: `["ctrl", "shift", "t"]`.
    Hotkey { keys: Vec<String> },
    TypeText { text: String },
    /// `element` is an id from the latest `Desktop::inspect` of that window.
    InvokeElement { hwnd: i64, element: u32 },
    SetElementText { hwnd: i64, element: u32, text: String },
    Click { x: i32, y: i32, button: MouseButton, count: u8 },
    MoveCursor { x: i32, y: i32 },
    /// Wheel notches; positive `dy` scrolls down.
    Scroll { x: i32, y: i32, dx: i32, dy: i32 },
    Drag { from: (i32, i32), to: (i32, i32) },
    CreateFolder { path: String },
    /// A new text file. Never replaces one.
    CreateFile { path: String, text: String },
    MovePath { from: String, to: String },
    CopyPath { from: String, to: String },
    /// A new file of another kind beside each of these. "C:\\x\\*.pdf" is the newest PDF in x; none means what is selected in Explorer or open in front.
    ConvertFile { #[serde(default)] paths: Vec<String>, to: FileKind },
    /// `permanent: false` sends to the Recycle Bin.
    DeletePath { path: String, permanent: bool },
    /// Saves what a window or monitor shows as a file; 0 seconds is a still picture. Neither of them means the window in front.
    Record { #[serde(default)] seconds: u32, hwnd: Option<i64>, monitor: Option<u32>, area: Option<Rect> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind { Pdf, Docx, Txt, Png, Jpg }
impl FileKind {
    pub fn ending(self) -> &'static str { match self { Self::Pdf => "pdf", Self::Docx => "docx", Self::Txt => "txt", Self::Png => "png", Self::Jpg => "jpg" } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowOp { Minimize, Maximize, Restore, Close, SnapLeft, SnapRight }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeOp { Set(u8), Up(u8), Down(u8), Mute, Unmute, ToggleMute }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaOp { Play, Pause, PlayPause, Next, Previous, Stop }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton { #[default] Left, Right, Middle }
