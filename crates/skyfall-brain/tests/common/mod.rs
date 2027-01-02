//! The desktop, apps and memory that tests/commands.tsv assumes.
#![allow(dead_code)]
use skyfall_brain::{Brain, Input, MemorySnapshot, Recent};
use skyfall_core::*;

pub const APPS: &[&str] = &["Notepad", "Google Chrome", "Microsoft Edge", "Visual Studio Code", "Spotify", "Slack", "Microsoft Word", "Microsoft Excel", "Microsoft PowerPoint",
    "File Explorer", "Calculator", "Settings", "WhatsApp", "Discord", "Figma", "Paint", "Photos", "Camera", "VLC media player", "OBS Studio", "Notion", "Telegram Desktop",
    "Zoom Workplace", "Windows Terminal", "Obsidian", "Adobe Photoshop 2024", "Adobe Premiere Pro 2024", "Steam", "Snipping Tool", "Microsoft Teams", "Outlook", "Task Manager"];

pub fn window(hwnd: i64, app: &str, title: &str) -> WindowInfo {
    WindowInfo { hwnd, app: app.into(), title: title.into(), foreground: hwnd == 1, rect: Rect { x: 0, y: 0, w: 800, h: 600 }, ..Default::default() }
}
pub fn desktop() -> DesktopContext {
    DesktopContext { windows: vec![
        window(1, "chrome", "lofi hip hop radio - YouTube - Google Chrome"), window(2, "notepad", "shopping list.txt - Notepad"),
        window(3, "code", "main.rs - skyfall - Visual Studio Code"), window(4, "slack", "general - Flipi - Slack"),
        window(5, "spotify", "Spotify Premium"), window(6, "excel", "Q3 budget.xlsx - Excel"), window(7, "explorer", "Downloads - File Explorer"),
    ] }
}
pub fn entries(names: &[&str]) -> Vec<AppEntry> { names.iter().map(|n| AppEntry { id: format!("id:{n}"), name: (*n).into(), aliases: vec![] }).collect() }
pub fn memory() -> MemorySnapshot {
    MemorySnapshot {
        aliases: vec![("my editor".into(), "visual studio code".into())],
        websites: vec![("flipi dashboard".into(), "https://flipi.example/dashboard".into())],
        vocabulary: ["Flipi", "Skyjet", "Rahul"].map(String::from).to_vec(),
        workflows: vec![("Morning routine".into(), vec![Action::PreviousWindow])],
        ..Default::default()
    }
}
pub fn brain() -> Brain {
    let mut b = Brain::new(&memory());
    b.set_apps(&entries(APPS));
    b
}
pub fn say(b: &Brain, text: &str) -> Resolution { hear(b, text, false, &Recent::default()) }
pub fn hear(b: &Brain, text: &str, partial: bool, recent: &Recent) -> Resolution {
    b.resolve(&Input { text, alternatives: &[], partial, asr_confidence: 1.0, ctx: &desktop(), recent })
}

fn snake<T: serde::Serialize>(v: T) -> String { serde_json::to_value(v).unwrap().as_str().unwrap_or_default().to_owned() }

fn action(a: &Action) -> String {
    let win = |h: &Option<i64>| match h { None | Some(1) => "fg".into(), Some(h) => desktop().windows.iter().find(|w| w.hwnd == *h).unwrap().app.clone() };
    match a {
        Action::OpenUrl { url } => format!("url:{}", url.trim_start_matches("https://").trim_start_matches("www.").trim_end_matches('/')),
        Action::LaunchApp { name, .. } => format!("app:{}", name.to_lowercase()),
        Action::OpenPath { path } => format!("path:{}", path.rsplit(std::path::MAIN_SEPARATOR).next().unwrap().to_lowercase().replace(if cfg!(target_os = "macos") { "movies" } else { "\0" }, "videos")),
        Action::SearchFiles { query } => format!("files:{query}"),
        Action::FocusWindow { hwnd, .. } => format!("focus:{}", if *hwnd == 1 { "chrome".into() } else { win(&Some(*hwnd)) }),
        Action::PreviousWindow => "previous".into(),
        Action::Window { op, hwnd } => format!("{}:{}", match op {
            WindowOp::Minimize => "min", WindowOp::Maximize => "max", WindowOp::Close => "close", WindowOp::SnapLeft => "left", WindowOp::SnapRight => "right", WindowOp::Restore => "restore",
        }, win(hwnd)),
        Action::Volume { op } => match op { VolumeOp::Set(n) => format!("vol:set:{n}"), VolumeOp::Up(_) => "vol:up".into(), VolumeOp::Down(_) => "vol:down".into(), o => format!("vol:{}", snake(o)) },
        Action::Brightness { op } => match op { VolumeOp::Set(n) => format!("light:set:{n}"), VolumeOp::Up(_) => "light:up".into(), _ => "light:down".into() },
        Action::Media { op } => format!("media:{}", snake(op)),
        Action::Hotkey { keys } => format!("key:{}", keys.join("+")),
        Action::TypeText { text } => format!("type:{text}"),
        Action::Scroll { dy, .. } => format!("scroll:{}", if *dy > 0 { "down" } else { "up" }),
        a => format!("{a:?}"),
    }
}

/// The label language of commands.tsv. `chrome` is the foreground window, so "fg" and "chrome" are the same place.
pub fn signature(r: &Resolution) -> String {
    match r {
        Resolution::Act { actions, .. } => actions.iter().map(action).collect::<Vec<_>>().join("+"),
        Resolution::Control { control: Control::Mode(m) } => format!("control:mode_{}", snake(m)),
        Resolution::Control { control } => format!("control:{}", snake(control)),
        Resolution::Clarify { .. } => "clarify".into(),
        Resolution::Escalate { .. } => "escalate".into(),
        Resolution::RunWorkflow { name } => format!("wf:{}", name.to_lowercase()),
        Resolution::Nothing => "nothing".into(),
    }
}
pub fn acts(sig: &str) -> bool { !matches!(sig, "clarify" | "escalate" | "nothing" | "-") }
