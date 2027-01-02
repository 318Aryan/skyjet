//! What `guard` needs of macOS: the windows that can be seen.
use crate::{ax, screens, win};
use skyfall_core::{Rect, ShotTarget, guard::{Kind, View}, policy::is_browser};
use std::{collections::HashMap, path::Path};

/// Apps made with Electron build their page only after the first question.
pub fn is_chromium(hwnd: i64) -> bool {
    let path = win::drawn_as(hwnd).and_then(|d| win::program(d.pid as u32)).unwrap_or_default();
    path.split_once(".app/").is_some_and(|(app, _)| Path::new(&format!("{app}.app/Contents/Frameworks/Electron Framework.framework")).exists())
}

/// Every window that can be seen, also menus and other small ones, front first; and the part of the desktop it is about.
/// What the system itself draws is left out, and so are the menus of a browser, which show no page.
pub fn views(target: ShotTarget, names: &mut HashMap<(i64, u32), String>) -> (Rect, Vec<View>) {
    let (mut all, own) = (win::drawn(), std::process::id() as i32);
    let screen = match target {
        ShotTarget::Monitor { index } => screens().into_iter().find(|m| m.index == index).map(|m| m.rect),
        ShotTarget::Window { hwnd } => { all.retain(|d| d.id == hwnd); all.first().map(|d| ax::to_rect(d.frame)) }
    };
    let mut front = all.iter().find(|d| d.layer == 0 && d.pid != own).map(|d| d.id);
    let views = all.into_iter().filter(|d| d.pid != own && d.alpha > 0.0).filter_map(|d| {
        let app = names.entry((d.id, d.pid as u32)).or_insert_with(|| win::app_of(d.pid)).clone();
        // A program that is starting or ending does not have its name.
        if app.is_empty() { names.remove(&(d.id, d.pid as u32)); }
        if d.layer != 0 && (matches!(app.as_str(), "windowserver" | "dock" | "control center" | "controlcenter" | "systemuiserver" | "wallpaper") || is_browser(&app)) { return None; }
        Some(View { hwnd: d.id, app, title: d.title, rect: ax::to_rect(d.frame), front: front.take_if(|f| *f == d.id).is_some(), solid: d.alpha >= 1.0 && d.layer == 0, kind: Kind::Unread })
    }).collect();
    (screen.unwrap_or_default(), views)
}
