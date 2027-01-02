//! Mouse and keyboard through Core Graphics events.
use crate::{ax, hotkeys, keys::{self, COMMAND, CONTROL, Combo, MODIFIERS, OPTION, SHIFT}, points, poll, watch::MARK, win};
use anyhow::{Result, anyhow, bail, ensure};
use objc2_core_foundation::{CFData, CFRetained, CFString, CFType, CGPoint};
use objc2_core_graphics::{CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGEventType, CGMouseButton, CGScrollEventUnit};
use skyfall_core::{MouseButton, Permit, Rect, key_name};
use std::{ffi::{c_ulong, c_void}, ptr::NonNull, sync::atomic::{AtomicBool, Ordering::SeqCst}, time::Duration};

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *mut CFType;
    fn TISGetInputSourceProperty(source: &CFType, key: &CFString) -> *const CFData;
    static kTISPropertyUnicodeKeyLayoutData: &'static CFString;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(layout: *const c_void, code: u16, action: u16, mods: u32, keyboard: u32, options: u32, dead: *mut u32, max: c_ulong, n: *mut c_ulong, out: *mut u16) -> i32;
}

/// Keys by code, then the three mouse buttons, that Skyjet holds down.
static HELD: [AtomicBool; 131] = [const { AtomicBool::new(false) }; 131];
const BUTTONS: usize = 128;

/// Nothing is sent unless the emergency stop would be heard.
fn ready() -> Result<()> {
    ax::allowed()?;
    ensure!(hotkeys::ready(), "the emergency stop is not active, so Skyjet does not touch the mouse or keyboard. Check its shortcut in Settings, and Skyjet in System Settings, Privacy & Security, Accessibility");
    Ok(())
}
/// While a password field has the keyboard, macOS hides all keys from Skyjet, also those of the emergency stop.
fn keys_ready() -> Result<()> {
    ready()?;
    ensure!(unsafe { IsSecureEventInputEnabled() } == 0 && !ax::in_password_field(), "a password field has the keyboard, and Skyjet never types into one");
    Ok(())
}

fn source() -> Option<CFRetained<CGEventSource>> {
    let s = CGEventSource::new(CGEventSourceStateID::Private)?;
    CGEventSource::set_user_data(Some(&s), MARK);
    // Otherwise macOS would ignore the person's own mouse for a moment after each event.
    CGEventSource::set_local_events_suppression_interval(Some(&s), 0.0);
    Some(s)
}
fn send(e: Option<impl std::ops::Deref<Target = CGEvent>>) -> Result<()> {
    let e = e.ok_or_else(|| anyhow!("macOS did not take the input"))?;
    CGEvent::set_integer_value_field(Some(&e), CGEventField::EventSourceUserData, MARK);
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&e));
    Ok(())
}
fn key(code: u16, mods: u64, down: bool) -> Result<()> {
    let e = CGEvent::new_keyboard_event(source().as_deref(), code, down);
    CGEvent::set_flags(e.as_deref(), CGEventFlags(mods));
    send(e)
}
/// The keys above the numbers, which reach whatever plays. AppKit alone can make such an event.
pub fn media_key(code: isize, permit: &Permit) -> Result<()> {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
    ready()?;
    permit.check()?;
    for state in [0xa, 0xb] {
        send(NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(NSEventType::SystemDefined, CGPoint { x: 0.0, y: 0.0 }, NSEventModifierFlags(state << 8), 0.0, 0, None, 8, code << 16 | (state as isize) << 8, -1).and_then(|e| e.CGEvent()))?;
    }
    Ok(())
}
fn here() -> CGPoint { CGEvent::location(CGEvent::new(None).as_deref()) }
fn mouse(kind: CGEventType, at: CGPoint, button: u32, count: i64) -> Result<()> {
    let e = CGEvent::new_mouse_event(source().as_deref(), kind, at, CGMouseButton(button));
    CGEvent::set_integer_value_field(e.as_deref(), CGEventField::MouseEventClickState, count);
    CGEvent::set_flags(e.as_deref(), CGEventFlags(0));
    send(e)
}
fn button(b: usize, at: CGPoint, count: i64, down: bool) -> Result<()> {
    use CGEventType as T;
    let kind = match (b, down) { (0, true) => T::LeftMouseDown, (0, false) => T::LeftMouseUp, (1, true) => T::RightMouseDown, (1, false) => T::RightMouseUp, (_, true) => T::OtherMouseDown, _ => T::OtherMouseUp };
    mouse(kind, at, b as u32, count)
}

/// Lets go of everything. Takes no lock, because it also runs for the emergency stop.
pub fn release_all() {
    for (i, held) in HELD.iter().enumerate() {
        if held.swap(false, SeqCst) { let _ = if i < BUTTONS { key(i as u16, 0, false) } else { button(i - BUTTONS, here(), 1, false) }; }
    }
}
struct Release;
impl Drop for Release { fn drop(&mut self) { release_all(); } }
fn held(i: usize, press: impl FnOnce() -> Result<()>, permit: &Permit) -> Result<()> {
    permit.alive()?;
    HELD[i].store(true, SeqCst);
    let r = press();
    // Stored again because an emergency release may have cleared it just before the event went out.
    HELD[i].store(r.is_ok(), SeqCst);
    r
}

/// The person may still hold the push-to-talk shortcut; typing then would trigger commands.
fn free_modifiers(permit: &Permit) -> Result<()> {
    let ok = poll(Duration::from_secs(2), || permit.cancelled() || CGEventSource::flags_state(CGEventSourceStateID::HIDSystemState).0 & MODIFIERS == 0);
    permit.check()?;
    ensure!(ok, "a modifier key is being held down on the keyboard");
    Ok(())
}

/// The person's keyboard layout, or the Latin one that macOS reads shortcuts with when they write in another script.
fn layout() -> Result<Vec<u8>> {
    crate::on_main(|_| unsafe {
        let source = CFRetained::from_raw(NonNull::new(TISCopyCurrentASCIICapableKeyboardLayoutInputSource())?);
        TISGetInputSourceProperty(&source, kTISPropertyUnicodeKeyLayoutData).as_ref().map(CFData::to_vec)
    })?.ok_or_else(|| anyhow!("macOS did not tell the keyboard layout"))
}
/// The character that a key writes.
fn writes(layout: &[u8], code: u16, mods: u64) -> String {
    let (mut dead, mut n, mut buf) = (0, 0, [0u16; 8]);
    // 0: pressed. 1: accents that wait for the next letter count as written.
    let failed = unsafe { UCKeyTranslate(layout.as_ptr().cast(), code, 0, if mods == SHIFT { 2 } else { 0 }, LMGetKbdType().into(), 1, &mut dead, 8, &mut n, buf.as_mut_ptr()) };
    if failed == 0 { String::from_utf16_lossy(&buf[..(n as usize).min(8)]) } else { String::new() }
}
/// The key for a character, and whether it needs Shift.
fn key_for(c: &str) -> Result<Combo> {
    let (c, layout) = (match c { "plus" => "+", "minus" => "-", c => c }, layout()?);
    [0, SHIFT].into_iter().find_map(|m| (0..=50).filter(|k| keys::types(*k)).find(|k| writes(&layout, *k, m) == c).map(|k| (m, k)))
        .ok_or_else(|| anyhow!("the keyboard layout has no key for \"{c}\""))
}

/// The same wish in the keys of a Mac. Skyjet's rules judge by what the keys do on Windows, so what has no such meaning here is refused.
fn translate(names: &[String], key_for: impl Fn(&str) -> Result<Combo>) -> Result<Combo> {
    let n: Vec<String> = names.iter().map(|n| key_name(n)).collect();
    let all = n.join("+");
    let has = |k: &str| n.iter().any(|x| x == k);
    let mut main = n.iter().filter(|k| !matches!(k.as_str(), "ctrl" | "alt" | "shift" | "win"));
    let (Some(k), None) = (main.next(), main.next()) else { bail!("press one key at a time, with its modifiers") };
    let (ctrl, alt, shift) = (has("ctrl"), has("alt"), if has("shift") { SHIFT } else { 0 });
    let no = || anyhow!("{all} has no equal on a Mac; use the app's menu or another action");
    ensure!(!has("win"), no());
    let arrow = |k: &str| keys::named(k).filter(|c| (123..=126).contains(c));
    Ok(match (ctrl, alt, k.as_str()) {
        (false, false, "home") => (COMMAND | shift, 123), (false, false, "end") => (COMMAND | shift, 124),
        (false, false, "f5") if shift == 0 => (COMMAND, key_for("r")?.1),
        (false, false, "f11") if shift == 0 => (COMMAND | CONTROL, key_for("f")?.1),
        (false, false, k) if k.starts_with('f') && k.len() > 1 => return Err(no()),
        (true, false, "tab") => (CONTROL | shift, keys::TAB),
        (true, false, "home") => (COMMAND | shift, 126), (true, false, "end") => (COMMAND | shift, 125),
        (true, false, "backspace" | "delete") => (OPTION, keys::named(k).ok_or_else(no)?),
        (true, false, "y") if shift == 0 => (COMMAND | SHIFT, key_for("z")?.1),
        (true, false, "h" | "space" | "esc") => return Err(no()),
        (true, false, k) => match arrow(k) { Some(c) => (OPTION | shift, c), None => match keys::named(k) { Some(c) => (COMMAND | shift, c), None => { let (m, c) = key_for(k)?; (COMMAND | shift | m, c) } } },
        // Back and forward.
        (false, true, "left") if shift == 0 => (COMMAND, key_for("[")?.1), (false, true, "right") if shift == 0 => (COMMAND, key_for("]")?.1),
        (false, true, "up") if shift == 0 => (COMMAND, 126),
        (_, true, _) => return Err(no()),
        (false, false, k) => match keys::named(k) { Some(c) => (shift, c), None => { let (m, c) = key_for(k)?; (shift | m, c) } },
    })
}

pub fn hotkey(names: &[String], permit: &Permit) -> Result<()> {
    let (mods, code) = translate(names, key_for)?;
    keys_ready()?;
    let target = win::foreground().ok_or_else(|| anyhow!("no window has the keyboard focus"))?;
    free_modifiers(permit)?;
    ensure!(in_front(target), "another window came to the front, so no key was pressed; look again");
    permit.check()?;
    keys_ready()?;
    let _guard = Release;
    // The modifiers as keys of their own: with the flags alone, macOS goes on counting them as held.
    let mut down = 0;
    for (m, c) in [(CONTROL, 59), (OPTION, 58), (SHIFT, 56), (COMMAND, 55)] { if mods & m != 0 { down |= m; held(c, || key(c as u16, down, true), permit)?; } }
    held(code.into(), || key(code, mods, true), permit)?;
    HELD[usize::from(code)].store(false, SeqCst);
    key(code, mods, false)?;
    release_all();
    std::thread::sleep(Duration::from_millis(15));
    Ok(())
}

/// An app that is busy for a moment does not tell its window. Another window ends it at once.
fn in_front(target: i64) -> bool {
    let now = std::cell::Cell::new(None);
    poll(Duration::from_millis(200), || { now.set(win::foreground()); now.get().is_some() });
    now.get() == Some(target)
}

/// Types only into `target`, which the caller has looked at.
pub fn type_text(target: i64, text: &str, permit: &Permit) -> Result<()> {
    keys_ready()?;
    let hands = permit.takeovers();
    free_modifiers(permit)?;
    for c in text.replace("\r\n", "\n").chars() {
        ensure!(in_front(target), "the focus moved to another window while typing, so Skyjet stopped");
        permit.check()?;
        keys_ready()?;
        ensure!(permit.takeovers() == hands, "the person took over while Skyjet was typing, so it stopped; look at the text before going on");
        let code = match c { '\n' | '\r' => 36, '\t' => keys::TAB, _ => 0 };
        // Down and up together, so nothing is ever left held.
        for down in [true, false] {
            if code != 0 { key(code, 0, down)?; continue; }
            let (e, mut units) = (CGEvent::new_keyboard_event(source().as_deref(), 0, down), [0u16; 2]);
            let units = c.encode_utf16(&mut units);
            unsafe { CGEvent::keyboard_set_unicode_string(e.as_deref(), units.len() as _, units.as_ptr()) };
            CGEvent::set_flags(e.as_deref(), CGEventFlags(0));
            send(e)?;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    Ok(())
}

fn point(x: i32, y: i32) -> CGPoint { let (x, y, ..) = points(Rect { x, y, w: 0, h: 0 }); CGPoint { x, y } }
fn glide(x: i32, y: i32, holding: bool) -> Result<bool> {
    let to = point(x, y);
    mouse(if holding { CGEventType::LeftMouseDragged } else { CGEventType::MouseMoved }, to, 0, 0)?;
    Ok(poll(Duration::from_millis(200), || { let h = here(); (h.x - to.x).abs() < 1.5 && (h.y - to.y).abs() < 1.5 }))
}
fn on_screen(x: i32, y: i32) -> bool { crate::screens().iter().any(|m| m.rect.contains(x, y)) }
pub fn move_to(x: i32, y: i32, permit: &Permit) -> Result<bool> {
    ready()?;
    ensure!(on_screen(x, y), "({x}, {y}) is outside every screen");
    permit.check()?;
    glide(x, y, false)
}

/// The window at this point, if Skyjet may use the mouse there.
fn target(x: i32, y: i32) -> Result<i64> { let d = win::at(x, y)?; win::usable(&d)?; Ok(d.id) }

pub fn click(x: i32, y: i32, b: MouseButton, count: u8, permit: &Permit) -> Result<()> {
    ready()?;
    let window = target(x, y)?;
    free_modifiers(permit)?;
    ensure!(move_to(x, y, permit)?, "the pointer did not reach ({x}, {y}), so nothing was clicked");
    let _guard = Release;
    let b = match b { MouseButton::Left => 0, MouseButton::Right => 1, MouseButton::Middle => 2 };
    for n in 1..=i64::from(count.clamp(1, 3)) {
        permit.check()?;
        ensure!(target(x, y)? == window, "another window came to that place, so it was not clicked; look again");
        held(BUTTONS + b, || button(b, point(x, y), n, true), permit)?;
        HELD[BUTTONS + b].store(false, SeqCst);
        button(b, point(x, y), n, false)?;
    }
    std::thread::sleep(Duration::from_millis(15));
    Ok(())
}

pub fn drag(from: (i32, i32), to: (i32, i32), permit: &Permit) -> Result<()> {
    ready()?;
    let window = target(from.0, from.1)?;
    target(to.0, to.1)?;
    free_modifiers(permit)?;
    ensure!(move_to(from.0, from.1, permit)?, "the pointer did not reach the start of the drag");
    permit.check()?;
    ensure!(target(from.0, from.1)? == window, "another window came to that place, so nothing was dragged; look again");
    let _guard = Release;
    held(BUTTONS, || button(0, point(from.0, from.1), 1, true), permit)?;
    let r = (|| {
        const STEPS: i32 = 20;
        for i in 1..=STEPS {
            std::thread::sleep(Duration::from_millis(8));
            permit.alive()?;
            let (x, y) = (from.0 + (to.0 - from.0) * i / STEPS, from.1 + (to.1 - from.1) * i / STEPS);
            if i == STEPS { ensure!(glide(x, y, true)?, "the pointer did not reach the end of the drag, so it was taken back"); } else if on_screen(x, y) { glide(x, y, true)?; }
        }
        std::thread::sleep(Duration::from_millis(50));
        Ok(permit.alive()?)
    })();
    // Letting go here would drop it wherever the pointer is. Esc takes a drag back.
    if r.is_err() { for down in [true, false] { let _ = key(keys::ESC, 0, down); } std::thread::sleep(Duration::from_millis(30)); }
    r?;
    HELD[BUTTONS].store(false, SeqCst);
    button(0, point(to.0, to.1), 1, false)
}

/// Lines that one notch of a mouse wheel moves.
const LINES: i32 = 3;
pub fn scroll(x: i32, y: i32, dx: i32, dy: i32, permit: &Permit) -> Result<()> {
    ready()?;
    target(x, y)?;
    ensure!(move_to(x, y, permit)?, "the pointer did not reach ({x}, {y}), so nothing was scrolled");
    let (dx, dy) = (dx.clamp(-100, 100), dy.clamp(-100, 100));
    for i in 0..dx.abs().max(dy.abs()) {
        permit.check()?;
        let step = |d: i32| if i < d.abs() { -d.signum() * LINES } else { 0 };
        let e = CGEvent::new_scroll_wheel_event2(source().as_deref(), CGScrollEventUnit::Line, 2, step(dy), step(dx), 0);
        CGEvent::set_flags(e.as_deref(), CGEventFlags(0));
        send(e)?;
        std::thread::sleep(Duration::from_millis(8));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_mean_the_same_as_on_windows() {
        let t = |k: &str| translate(&k.split('+').map(str::to_owned).collect::<Vec<_>>(), |c| if c == "plus" { Ok((SHIFT, 24)) } else { Ok((0, keys::parse_shortcut(&format!("ctrl+{c}"))?.1)) });
        for (k, to) in [("ctrl+c", (COMMAND, 8)), ("cmd+c", (COMMAND, 8)), ("ctrl+shift+t", (COMMAND | SHIFT, 17)), ("ctrl+tab", (CONTROL, 48)), ("ctrl+shift+right", (OPTION | SHIFT, 124)), ("home", (COMMAND, 123)),
            ("ctrl+y", (COMMAND | SHIFT, 6)), ("alt+left", (COMMAND, 33)), ("f5", (COMMAND, 15)), ("enter", (0, 36)), ("a", (0, 0)), ("ctrl+backspace", (OPTION, 51)), ("ctrl+plus", (COMMAND | SHIFT, 24))] { assert_eq!(t(k).unwrap(), to, "{k}"); }
        for k in ["win+r", "alt+f4", "ctrl+h", "insert", "volumeup", "ctrl+alt+x", "ctrl+a+b", "ctrl"] { assert!(t(k).is_err(), "{k}"); }
    }
    #[test]
    fn nothing_is_sent_without_the_emergency_stop() {
        let permit = skyfall_core::Gate::new().permit();
        assert!(move_to(10, 10, &permit).is_err() && hotkey(&["a".into()], &permit).is_err() && type_text(1, "x", &permit).is_err() && click(1, 1, MouseButton::Left, 1, &permit).is_err());
    }
}
