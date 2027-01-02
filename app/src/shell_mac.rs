//! The same for macOS. Everything outside Tauri counts in `skyfall_mac::pixels`, one scale for all screens, because Tauri's own pixels
//! have another meaning on each screen and would put Skyjet's windows in the wrong place on a second one.
use anyhow::Result;
use skyfall_core::Rect;
use tauri::{LogicalPosition, LogicalSize, Monitor, PhysicalPosition, PhysicalSize, WebviewWindow};

pub type Handle = WebviewWindow;
pub fn handle(w: &WebviewWindow) -> Option<Handle> { Some(w.clone()) }

pub enum Reveal { Show, /** Without the keyboard. */ Quietly, Hide }
pub fn reveal(w: &WebviewWindow, how: Reveal) {
    match how { Reveal::Show => { let _ = w.show(); } Reveal::Hide => { let _ = w.hide(); } Reveal::Quietly => on_main(w, |w| skyfall_mac::window::to_front(w)) }
}
pub fn visible(w: &Handle) -> bool { w.is_visible().unwrap_or(false) }
pub fn cursor() -> Option<(i32, i32)> { skyfall_mac::cursor() }
pub fn pressed() -> bool { skyfall_mac::button_down() }

fn rect(p: PhysicalPosition<i32>, s: PhysicalSize<u32>, scale: f64) -> Rect {
    let (p, s) = (p.to_logical::<f64>(scale), s.to_logical::<f64>(scale));
    skyfall_mac::pixels(p.x, p.y, s.width, s.height)
}
pub fn frame(w: &Handle) -> Option<Rect> { Some(rect(w.outer_position().ok()?, w.outer_size().ok()?, w.scale_factor().ok()?)) }
pub fn page_frame(w: &WebviewWindow) -> Option<Rect> { frame(w) }
pub fn set_frame(w: &Handle, to: Rect) -> Result<()> {
    let (x, y, width, height) = skyfall_mac::points(to);
    w.set_size(LogicalSize::new(width, height))?;
    Ok(w.set_position(LogicalPosition::new(x, y))?)
}
pub fn work_area(m: &Monitor) -> Rect { let a = m.work_area(); rect(a.position, a.size, m.scale_factor()) }
pub fn cover(w: &WebviewWindow, m: &Monitor) -> tauri::Result<()> {
    w.set_position(m.position().to_logical::<f64>(m.scale_factor()))?;
    w.set_size(m.size().to_logical::<f64>(m.scale_factor()))
}

pub fn to_back(w: &WebviewWindow) { on_main(w, |w| skyfall_mac::window::to_back(w)); }
pub fn to_top(w: &WebviewWindow) { on_main(w, |w| skyfall_mac::window::to_front(w)); }
/// Asks the system, which also knows when Tauri's order has really arrived.
pub fn lets_mouse_through(w: &Handle) -> bool { ask_main(w, |w| skyfall_mac::window::ignores_mouse(w)).unwrap_or(false) }
/// Nothing that can be seen is behind it but the desktop.
pub fn hindmost(w: &Handle) -> bool { ask_main(w, |w| skyfall_mac::window::number(w)).is_some_and(skyfall_mac::window::hindmost) }

/// AppKit may only be used on the main thread.
fn on_main(w: &WebviewWindow, f: impl FnOnce(*mut std::ffi::c_void) + Send + 'static) {
    let own = w.clone();
    let _ = w.run_on_main_thread(move || if let Ok(h) = own.ns_window() { f(h) });
}
/// `None` if the main thread is busy for long.
fn ask_main<T: Send + 'static>(w: &WebviewWindow, f: impl FnOnce(*mut std::ffi::c_void) -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    on_main(w, move |h| { let _ = tx.send(f(h)); });
    rx.recv_timeout(std::time::Duration::from_millis(500)).ok()
}
