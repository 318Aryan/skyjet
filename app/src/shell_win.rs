//! The Windows calls of `shell`, which Tauri has no equal for.
use anyhow::Result;
use skyfall_core::Rect;
use tauri::{Monitor, WebviewWindow};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TRANSPARENT, GW_HWNDNEXT, GetClassNameW, GetCursorPos, GetSystemMetrics, GetWindow, GetWindowRect, HWND_BOTTOM, IsIconic, IsWindowVisible, SW_HIDE, SW_SHOW, HWND_TOPMOST, SM_SWAPBUTTON, SW_SHOWNOACTIVATE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow};

pub type Handle = HWND;
pub fn handle(w: &WebviewWindow) -> Option<Handle> { w.hwnd().map_err(|e| tracing::error!("window: {e}")).ok().map(|h| HWND(h.0)) }

pub enum Reveal { Show, /** Without the keyboard. */ Quietly, Hide }
/// Shows or hides a window natively: Tauri's own `show` always takes the keyboard.
pub fn reveal(w: &WebviewWindow, how: Reveal) {
    let Some(h) = handle(w) else { return };
    let _ = unsafe { ShowWindow(h, match how { Reveal::Show => SW_SHOW, Reveal::Quietly => SW_SHOWNOACTIVATE, Reveal::Hide => SW_HIDE }) };
}
pub fn visible(h: &Handle) -> bool { unsafe { IsWindowVisible(*h) }.as_bool() }

/// `None` while the PC is locked.
pub fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok().map(|()| (p.x, p.y))
}
/// Whether the main mouse button is down. `GetAsyncKeyState` does not know of swapped buttons.
pub fn pressed() -> bool { unsafe { GetAsyncKeyState(i32::from(if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON.0 } else { VK_LBUTTON.0 })) < 0 } }

pub fn frame(h: &Handle) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(*h, &mut r) }.ok()?;
    Some(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
}
pub fn set_frame(h: &Handle, to: Rect) -> Result<()> { Ok(unsafe { SetWindowPos(*h, None, to.x, to.y, to.w, to.h, SWP_NOZORDER | SWP_NOACTIVATE) }?) }
/// A page of Skyjet, on the desktop.
pub fn page_frame(w: &WebviewWindow) -> Option<Rect> {
    let (p, s) = (w.outer_position().ok()?, w.outer_size().ok()?);
    Some(Rect { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 })
}
pub fn work_area(m: &Monitor) -> Rect { let a = m.work_area(); Rect { x: a.position.x, y: a.position.y, w: a.size.width as i32, h: a.size.height as i32 } }
pub fn cover(w: &WebviewWindow, m: &Monitor) -> tauri::Result<()> { w.set_position(*m.position())?; w.set_size(*m.size()) }

pub fn to_back(w: &WebviewWindow) { if let Some(h) = handle(w) { let _ = unsafe { SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) }; } }
pub fn to_top(w: &WebviewWindow) { if let Some(h) = handle(w) { let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) }; } }
/// Windows sends the mouse past a window only once this style is really set.
pub fn lets_mouse_through(h: &Handle) -> bool { (unsafe { GetWindowLongPtrW(*h, GWL_EXSTYLE) } & WS_EX_TRANSPARENT.0 as isize) != 0 }

/// Nothing that can be seen is behind it but the desktop. A window that is minimized later lands there too, and so do empty ones of consoles.
pub fn hindmost(h: &Handle) -> bool {
    let mut next = *h;
    while let Ok(n) = unsafe { GetWindow(next, GW_HWNDNEXT) } {
        let mut class = [0u16; 16];
        let len = unsafe { GetClassNameW(n, &mut class) }.max(0) as usize;
        let mut r = RECT::default();
        let seen = unsafe { IsWindowVisible(n).as_bool() && !IsIconic(n).as_bool() && GetWindowRect(n, &mut r).is_ok() } && r.right > r.left && r.bottom > r.top;
        if seen && !matches!(String::from_utf16_lossy(&class[..len]).as_str(), "Progman" | "WorkerW") { return false; }
        next = n;
    }
    true
}
