//! What Tauri cannot do with Skyjet's own windows. Each takes the `NSWindow` from Tauri, and is called on the main thread.
use objc2_app_kit::NSWindow;
use objc2_core_foundation::{CFDictionary, CFNumber, CFString};
use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowLayer};
use std::ffi::c_void;

/// Tauri hands out the pointer of a live window, and only on the main thread.
fn with<T>(w: *mut c_void, f: impl FnOnce(&NSWindow) -> T) -> Option<T> { unsafe { w.cast::<NSWindow>().as_ref() }.map(f) }

/// Shows it in front, without the keyboard.
pub fn to_front(w: *mut c_void) { with(w, |w| w.orderFrontRegardless()); }
pub fn to_back(w: *mut c_void) { with(w, |w| w.orderBack(None)); }
pub fn ignores_mouse(w: *mut c_void) -> bool { with(w, |w| w.ignoresMouseEvents()).unwrap_or(false) }
pub fn number(w: *mut c_void) -> i64 { with(w, |w| w.windowNumber() as i64).unwrap_or(0) }

/// No other ordinary window is behind it. May be called on any thread.
pub fn hindmost(number: i64) -> bool {
    let Ok(id) = u32::try_from(number) else { return false };
    let Some(all) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenBelowWindow, id) else { return false };
    let all = unsafe { all.cast_unchecked::<CFDictionary<CFString, CFNumber>>() };
    // The desktop and its icons are in layers of their own.
    !all.iter().any(|w| w.get(unsafe { kCGWindowLayer }).and_then(|n| n.as_i64()) == Some(0))
}
