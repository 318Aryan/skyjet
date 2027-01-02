//! What `guard` needs of Windows: the windows that can be seen.
use crate::{shot, win};
use skyfall_core::{Rect, ShotTarget, guard::{Kind, View}};
use std::collections::HashMap;
use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongW, WS_EX_LAYERED, WS_EX_TRANSPARENT};

pub fn is_chromium(hwnd: i64) -> bool { win::is_chromium(win::hwnd(hwnd)) }

/// Every window that can be seen, also menus and other small ones without a title, front first; and the part of the desktop it is about.
pub fn views(target: ShotTarget, names: &mut HashMap<(i64, u32), String>) -> (Rect, Vec<View>) {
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
