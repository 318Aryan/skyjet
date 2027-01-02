//! Keys by their place on the keyboard.
use anyhow::{Result, anyhow, bail, ensure};
use objc2_core_graphics::CGEventFlags;
use skyfall_core::key_name;

pub const SHIFT: u64 = CGEventFlags::MaskShift.0;
pub const CONTROL: u64 = CGEventFlags::MaskControl.0;
pub const OPTION: u64 = CGEventFlags::MaskAlternate.0;
pub const COMMAND: u64 = CGEventFlags::MaskCommand.0;
pub const MODIFIERS: u64 = SHIFT | CONTROL | OPTION | COMMAND;

/// Modifiers and key.
pub type Combo = (u64, u16);

pub const ESC: u16 = 53;
pub const TAB: u16 = 48;

/// Keys that are the same on every layout.
pub fn named(n: &str) -> Option<u16> {
    const F: [u16; 20] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90];
    Some(match n {
        "enter" => 36, "esc" => ESC, "tab" => TAB, "space" => 49, "backspace" => 51, "delete" => 117, "home" => 115, "end" => 119,
        "pageup" | "pgup" | "page_up" => 116, "pagedown" | "pgdn" | "page_down" => 121,
        "up" | "arrowup" => 126, "down" | "arrowdown" => 125, "left" | "arrowleft" => 123, "right" | "arrowright" => 124,
        _ => return n.strip_prefix('f').and_then(|f| F.get(f.parse::<usize>().ok()?.checked_sub(1)?)).copied(),
    })
}

/// On the American layout, which is also how the global shortcuts of the other library count.
fn placed(n: &str) -> Option<u16> {
    const ROW: &str = "asdfhgzxcv\0bqweryt123465=97-80]ou[ip\0lj'k;\\,/nm.\0\0`";
    let n = match n { "plus" => "=", "minus" => "-", n => n };
    let mut c = n.chars();
    let (Some(c), None) = (c.next(), c.next()) else { return None };
    ROW.find(c).filter(|_| c != '\0').map(|i| i as u16)
}

/// A global shortcut such as `Ctrl+Alt+Backspace`. Here Ctrl is Control, Alt is Option and Super is Command.
pub fn parse_shortcut(s: &str) -> Result<Combo> {
    let (mut mods, mut main) = (0, None);
    for part in s.split('+') {
        let lower = part.trim().to_lowercase();
        match lower.as_str() {
            "super" | "cmd" | "command" | "meta" | "win" => { mods |= COMMAND; continue }
            "ctrl" | "control" => { mods |= CONTROL; continue }
            "alt" | "option" => { mods |= OPTION; continue }
            "shift" => { mods |= SHIFT; continue }
            _ => {}
        }
        let n = key_name(part);
        let Some(code) = named(&n).or_else(|| placed(&n)) else { bail!("unknown key \"{part}\"") };
        ensure!(main.replace(code).is_none(), "\"{s}\" has more than one main key");
    }
    let main = main.ok_or_else(|| anyhow!("\"{s}\" needs a key besides the modifiers"))?;
    ensure!(mods & !SHIFT != 0 || is_f(main), "\"{s}\" needs Ctrl, Alt or Command, or it would block normal typing");
    Ok((mods, main))
}
fn is_f(code: u16) -> bool { (1..=20).any(|f| named(&format!("f{f}")) == Some(code)) }
/// Writes something when pressed.
pub fn types(code: u16) -> bool { code <= 50 && !matches!(code, 36 | TAB | 49) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcuts_are_read() {
        assert_eq!(parse_shortcut("Ctrl+Alt+Backspace").unwrap(), (CONTROL | OPTION, 51));
        assert_eq!(parse_shortcut("super+shift+k").unwrap(), (COMMAND | SHIFT, 40));
        assert_eq!(parse_shortcut("F9").unwrap(), (0, 101));
        assert_eq!(["a", "b", "m", "0", "5", "`", "n", "p", "l"].map(|k| placed(k).unwrap()), [0, 11, 46, 29, 23, 50, 45, 35, 37]);
        for bad in ["S", "Shift+S", "Ctrl+Alt", "Ctrl+A+B", "Ctrl+Nothing"] { assert!(parse_shortcut(bad).is_err(), "{bad}"); }
    }
}
