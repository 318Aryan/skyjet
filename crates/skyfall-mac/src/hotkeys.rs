//! The emergency-stop shortcut, on its own thread that shares nothing with the rest of Skyjet.
use crate::{keys::{COMMAND, CONTROL, Combo, MODIFIERS, SHIFT, parse_shortcut, types}, tap::{self, Tap}};
use anyhow::Result;
use objc2_core_graphics::{CGEvent, CGEventField, CGEventType};
use std::sync::{Mutex, Weak, Arc};

/// Dropping it ends the shortcut.
pub struct StopThread { _tap: Arc<Tap> }

/// The running one. Skyjet sends no input without it.
static RUNNING: Mutex<Weak<Tap>> = Mutex::new(Weak::new());
/// Whether the stop keys would be heard now.
pub fn ready() -> bool { skyfall_core::lock(&RUNNING).upgrade().is_some_and(|t| t.up()) }

pub fn same_keys(a: &str, b: &str) -> bool { matches!((parse_shortcut(a), parse_shortcut(b)), (Ok(a), Ok(b)) if a == b) }

/// Why these keys must not become a global shortcut even when macOS would allow it.
pub fn unsuitable(keys: &str) -> Option<String> {
    let (mods, code) = match parse_shortcut(keys) { Ok(k) => k, Err(e) => return Some(e.to_string()) };
    const SYSTEM: [&str; 9] = ["Super+Tab", "Super+Space", "Super+Q", "Super+W", "Super+Alt+Esc", "Super+Ctrl+Q", "Super+Shift+Q", "Ctrl+Up", "Ctrl+Down"];
    if SYSTEM.iter().any(|w| same_keys(w, keys)) { return Some(format!("{keys} belongs to macOS")); }
    if !types(code) { return None; }
    if mods & (COMMAND | CONTROL) == 0 { return Some(format!("{keys} writes a character. Add Ctrl or Command")); }
    (mods == COMMAND || mods == CONTROL || mods == COMMAND | SHIFT).then(|| format!("{keys} is used inside many apps and would stop working there. Add Alt"))
}

/// The keys alone, whatever else is on the keyboard, such as Caps Lock.
pub(crate) fn pressed(e: &CGEvent) -> Combo {
    (CGEvent::flags(Some(e)).0 & MODIFIERS, CGEvent::integer_value_field(Some(e), CGEventField::KeyboardEventKeycode) as u16)
}

/// macOS hides the keys from every app while a password field has the keyboard, and until the Accessibility permission is given.
/// For those moments the app registers the same keys with macOS too.
pub fn spawn_stop_thread(shortcut: &str, on_stop: impl Fn() + Send + 'static) -> Result<StopThread> {
    let combo = parse_shortcut(shortcut)?;
    let tap = Arc::new(tap::listen("skyfall-stop", tap::mask(&[CGEventType::KeyDown]), move |_, e| {
        if pressed(e) == combo && CGEvent::integer_value_field(Some(e), CGEventField::KeyboardEventAutorepeat) == 0 { on_stop(); }
    })?);
    *skyfall_core::lock(&RUNNING) = Arc::downgrade(&tap);
    Ok(StopThread { _tap: tap })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::OPTION;
    #[test]
    fn conflicts_are_found_however_they_are_written() {
        assert!(same_keys("Ctrl+Alt+S", "alt+ctrl+s") && !same_keys("Ctrl+Alt+S", "Ctrl+S"));
        for taken in ["Super+Tab", "Super+Q", "Ctrl+S", "Super+C", "Alt+S", "Super+Shift+S", "S", "Ctrl+Alt"] { assert!(unsuitable(taken).is_some(), "{taken}"); }
        for fine in ["Ctrl+Alt+S", "Ctrl+Alt+Space", "Ctrl+Alt+Backspace", "Super+Alt+J", "F9"] { assert_eq!(unsuitable(fine), None, "{fine}"); }
        assert_eq!(OPTION | CONTROL, parse_shortcut("Ctrl+Alt+S").unwrap().0);
    }
}
