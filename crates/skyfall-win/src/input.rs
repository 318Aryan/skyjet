//! Mouse and keyboard through SendInput.
use crate::win;
use anyhow::{Result, anyhow, bail, ensure};
use skyfall_core::{MouseButton, Permit, key_name};
use std::{sync::atomic::{AtomicBool, Ordering::SeqCst}, time::Duration};
use windows::Win32::{
    Foundation::{HWND, LPARAM, POINT, WPARAM},
    Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint},
    UI::{Controls::EM_REPLACESEL, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows::core::HSTRING;

/// Marks our events in `dwExtraInfo` so that takeover detection can ignore them.
pub const TAG: usize = 0x534B_5946;

/// Keys and mouse buttons (by virtual key) that Skyfall holds down.
static HELD: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];

fn send(events: &[INPUT]) -> Result<()> {
    ensure!(!win::unseen(), "no input in this test");
    let n = unsafe { SendInput(events, size_of::<INPUT>() as i32) };
    ensure!(n as usize == events.len(), "Windows blocked the input");
    Ok(())
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: TAG } } }
}

fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: TAG } } }
}

/// An input event that does nothing, sent only to gain the right to change the foreground window.
pub fn nudge() { let _ = send(&[mouse(MOUSE_EVENT_FLAGS(0), 0, 0, 0)]); }

fn extended(vk: u16) -> bool {
    matches!(VIRTUAL_KEY(vk), VK_INSERT | VK_DELETE | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN
        | VK_LWIN | VK_RWIN | VK_APPS | VK_RCONTROL | VK_RMENU | VK_DIVIDE | VK_NUMLOCK | VK_SNAPSHOT) || (0xA6..=0xB7).contains(&vk)
}

fn event(vk: u16, down: bool) -> INPUT {
    let button = |d, u| mouse(if down { d } else { u }, 0, 0, 0);
    match VIRTUAL_KEY(vk) {
        VK_LBUTTON => button(MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        VK_RBUTTON => button(MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        VK_MBUTTON => button(MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        _ => {
            let mut f = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
            if extended(vk) { f |= KEYEVENTF_EXTENDEDKEY; }
            key(vk, unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16, f)
        }
    }
}

/// The caller has called `check`. A pause here would leave the keys before this one held.
fn down(vk: u16, permit: &Permit) -> Result<()> {
    permit.alive()?;
    HELD[vk as usize].store(true, SeqCst);
    let r = send(&[event(vk, true)]);
    // Stored again because an emergency release may have cleared it just before the event went out.
    HELD[vk as usize].store(r.is_ok(), SeqCst);
    r
}

/// Fails while Windows asks for permission or is locked. Then it stays noted as held, and the next release tries again.
fn up(vk: u16) { if HELD[vk as usize].swap(false, SeqCst) && send(&[event(vk, false)]).is_err() { HELD[vk as usize].store(true, SeqCst); } }

/// Lock-free: runs on the emergency-stop thread.
pub fn release_all() { (1..256).for_each(up); }

/// Releases whatever is still down on every exit path. Letting go is never held back by a cancelled permit.
struct Release;
impl Drop for Release { fn drop(&mut self) { release_all(); } }

/// Virtual keys for one key name; a symbol may need Shift.
fn keys_for(name: &str) -> Result<Vec<u16>> {
    let n = key_name(name);
    let named = match n.as_str() {
        "ctrl" => VK_CONTROL, "shift" => VK_SHIFT, "alt" => VK_MENU,
        "win" => VK_LWIN,
        "enter" => VK_RETURN, "esc" => VK_ESCAPE, "tab" => VK_TAB, "space" => VK_SPACE,
        "backspace" => VK_BACK, "delete" => VK_DELETE, "insert" => VK_INSERT,
        "home" => VK_HOME, "end" => VK_END, "pageup" | "pgup" | "page_up" => VK_PRIOR, "pagedown" | "pgdn" | "page_down" => VK_NEXT,
        "up" | "arrowup" => VK_UP, "down" | "arrowdown" => VK_DOWN, "left" | "arrowleft" => VK_LEFT, "right" | "arrowright" => VK_RIGHT,
        "printscreen" | "prtsc" => VK_SNAPSHOT, "capslock" => VK_CAPITAL, "menu" => VK_APPS, "pause" => VK_PAUSE,
        "volumeup" => VK_VOLUME_UP, "volumedown" => VK_VOLUME_DOWN, "volumemute" => VK_VOLUME_MUTE,
        "playpause" => VK_MEDIA_PLAY_PAUSE, "nexttrack" => VK_MEDIA_NEXT_TRACK, "previoustrack" => VK_MEDIA_PREV_TRACK,
        "plus" => return keys_for("+"), "minus" => VK_OEM_MINUS,
        _ => VIRTUAL_KEY(0),
    };
    if named.0 != 0 { return Ok(vec![named.0]); }
    if let Some(f) = n.strip_prefix('f').and_then(|f| f.parse::<u16>().ok()) && (1..=24).contains(&f) { return Ok(vec![VK_F1.0 + f - 1]); }
    let mut c = n.encode_utf16();
    let (Some(ch), None) = (c.next(), c.next()) else { bail!("unknown key \"{name}\"") };
    if let Ok(b) = u8::try_from(ch) && b.is_ascii_alphanumeric() { return Ok(vec![b.to_ascii_uppercase() as u16]); }
    let scan = unsafe { VkKeyScanExW(ch, GetKeyboardLayout(GetWindowThreadProcessId(win::foreground(), None))) };
    ensure!(scan != -1, "the keyboard layout has no key for \"{name}\"");
    let mods = [(1, VK_SHIFT), (2, VK_CONTROL), (4, VK_MENU)];
    Ok(mods.iter().filter(|(bit, _)| (scan >> 8) & bit != 0).map(|(_, k)| k.0).chain([(scan & 0xFF) as u16]).collect())
}

/// Modifiers and main key of a shortcut such as `Ctrl+Alt+Backspace`.
pub fn parse_shortcut(s: &str) -> Result<(HOT_KEY_MODIFIERS, u32)> {
    let (mut mods, mut main) = (HOT_KEY_MODIFIERS(0), None);
    for part in s.split('+') {
        for vk in keys_for(part)? {
            match VIRTUAL_KEY(vk) {
                VK_CONTROL => mods |= MOD_CONTROL,
                VK_MENU => mods |= MOD_ALT,
                VK_SHIFT => mods |= MOD_SHIFT,
                VK_LWIN => mods |= MOD_WIN,
                _ => ensure!(main.replace(vk).is_none(), "\"{s}\" has more than one main key"),
            }
        }
    }
    let main = main.ok_or_else(|| anyhow!("\"{s}\" needs a key besides the modifiers"))?;
    ensure!(mods.0 & !MOD_SHIFT.0 != 0 || (VK_F1.0..=VK_F24.0).contains(&main), "\"{s}\" needs Ctrl, Alt or Win, or it would block normal typing");
    Ok((mods, main as u32))
}

pub fn modifiers_free() -> bool { [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().all(|k| unsafe { GetAsyncKeyState(k.0 as i32) } >= 0) }

/// The user may still hold the push-to-talk shortcut; typing then would trigger commands.
fn wait_for_free_modifiers(permit: &Permit) -> Result<()> {
    let ok = crate::poll(Duration::from_secs(2), || permit.cancelled() || modifiers_free());
    permit.check()?;
    ensure!(ok, "a modifier key is being held down on the keyboard");
    Ok(())
}

/// The window that will receive keystrokes, checked for rights.
fn key_target() -> Result<HWND> {
    crate::poll(Duration::from_millis(500), || !win::foreground().is_invalid());
    let h = win::foreground();
    ensure!(!h.is_invalid(), "no window has the keyboard focus");
    win::ensure_controllable(h)?;
    Ok(h)
}

pub fn hotkey(names: &[String], permit: &Permit) -> Result<()> {
    let mut vks: Vec<u16> = vec![];
    for n in names { for vk in keys_for(n)? { if !vks.contains(&vk) { vks.push(vk); } } }
    ensure!(!vks.is_empty(), "no keys given");
    let target = key_target()?;
    wait_for_free_modifiers(permit)?;
    let _guard = Release;
    ensure!(win::foreground() == target, "another window came to the front, so no key was pressed; look again");
    permit.check()?;
    for vk in &vks { down(*vk, permit)?; }
    vks.iter().rev().for_each(|vk| up(*vk));
    handled(target);
    Ok(())
}

/// One key without a target check: for media keys, which go to the system, or after `hotkey` checked.
pub fn press(vk: VIRTUAL_KEY, permit: &Permit) -> Result<()> {
    let _guard = Release;
    permit.check()?;
    down(vk.0, permit)
}
/// One key for this window only.
pub fn press_in(target: HWND, vk: VIRTUAL_KEY, permit: &Permit) -> Result<()> {
    permit.check()?;
    ensure!(win::foreground() == target, "another window came to the front, so no key was pressed; look again");
    press(vk, permit)
}

/// One key for the system, down and up in one go: nothing stays held, so it may come beside another input sequence.
pub fn tap(vk: VIRTUAL_KEY, permit: &Permit) -> Result<()> {
    permit.check()?;
    send(&[event(vk.0, true), event(vk.0, false)])
}

/// The control in this window that has the keyboard, also when another process draws it.
fn focused_in(target: HWND) -> Option<HWND> {
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(target, None), &mut info) }.ok()?;
    Some(info.hwndFocus).filter(|h| !h.is_invalid())
}

/// Classic edit controls and Notepad take the whole text in one message, at the caret and undoable.
/// Notepad also has to: it drops and repeats characters that arrive as fast key events.
fn insert(target: HWND, text: &str, permit: &Permit) -> Result<bool> {
    let Some(h) = focused_in(target) else { return Ok(false) };
    let class = win::class(h).to_lowercase();
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_STYLE) as i32;
        // In a single-line field a newline means Enter, which only a key press can do.
        if !(class == "edit" || class.starts_with("richedit")) || style & ES_READONLY != 0 || (text.contains(['\n', '\r']) && style & ES_MULTILINE == 0) { return Ok(false); }
        let text = HSTRING::from(text.replace("\r\n", "\n").replace('\n', "\r\n"));
        permit.check()?;
        let r = SendMessageTimeoutW(h, EM_REPLACESEL, WPARAM(1), LPARAM(text.as_ptr() as isize), SMTO_ABORTIFHUNG, 3000, None);
        ensure!(r.0 != 0, "the app stopped responding while typing");
    }
    Ok(true)
}

/// Waits until the app has worked through what was sent. A window handles a sent message only between two
/// queued ones, so a few round trips outlast the handful of messages that one character causes.
fn settle(target: HWND) -> Result<()> {
    let to = focused_in(target).unwrap_or(target);
    unsafe {
        for _ in 0..6 {
            let r = SendMessageTimeoutW(to, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 2000, None);
            // A window that closed because of the key just typed is not an error here.
            ensure!(r.0 != 0 || !IsWindow(Some(to)).as_bool(), "the app stopped responding while typing");
        }
    }
    Ok(())
}

/// Lets the app act on a key or click, so that whoever looks next does not see the state from before it.
fn handled(target: HWND) {
    std::thread::sleep(Duration::from_millis(1));
    // The input went out either way; a busy or closed app is no failure of it.
    let _ = settle(target);
}

/// Splits text into runs of at most `max` characters that also end after Enter or Tab, which may move the focus.
fn parts(text: &str, max: usize) -> impl Iterator<Item = &str> {
    text.split_inclusive(['\n', '\r', '\t']).flat_map(move |line| {
        let starts: Vec<usize> = line.char_indices().step_by(max).map(|(i, _)| i).chain([line.len()]).collect();
        (1..starts.len()).map(move |i| &line[starts[i - 1]..starts[i]]).collect::<Vec<_>>()
    })
}

/// Each character goes out complete, press and release together, so nothing is ever left held.
fn typed(part: &str) -> Vec<INPUT> {
    part.chars().flat_map(|c| match c {
        '\n' | '\r' => [true, false].map(|d| event(VK_RETURN.0, d)).to_vec(),
        '\t' => [true, false].map(|d| event(VK_TAB.0, d)).to_vec(),
        _ => c.encode_utf16(&mut [0; 2]).iter().flat_map(|u| [key(0, *u, KEYEVENTF_UNICODE), key(0, *u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]).collect(),
    }).collect()
}

/// One character without a target check, for whoever checks the target.
pub fn put(c: char, permit: &Permit) -> Result<()> {
    permit.check()?;
    send(&typed(c.encode_utf8(&mut [0; 4])))
}

/// How many characters may go out at once. Browser engines queue every key in order, also inside another app's window (Teams, Outlook).
/// Other apps get one at a time: some drop or repeat characters that come faster.
fn batch(window: &str, focused: &str) -> usize { if [window, focused].iter().any(|c| c.starts_with("Chrome_WidgetWin")) || window == "MozillaWindowClass" { 24 } else { 1 } }

/// Types only into `target`, which the caller has looked at.
pub fn type_text(target: HWND, text: &str, permit: &Permit) -> Result<()> {
    ensure!(key_target()? == target, "another window came to the front, so nothing was typed; look again");
    let hands = permit.takeovers();
    wait_for_free_modifiers(permit)?;
    ensure!(win::foreground() == target, "another window came to the front, so nothing was typed; look again");
    if insert(target, text, permit)? { return Ok(()); }
    let batch = batch(&win::class(target), &focused_in(target).map(win::class).unwrap_or_default());
    type_keys(target, text, batch, hands, permit)
}

/// Key by key, `batch` characters at once; `hands` is the takeover count when the caller looked at the target.
pub fn type_keys(target: HWND, text: &str, batch: usize, hands: u64, permit: &Permit) -> Result<()> {
    for part in parts(&text.replace("\r\n", "\n"), batch) {
        ensure!(win::foreground() == target, "the focus moved to another window while typing, so Skyfall stopped");
        permit.check()?;
        ensure!(permit.takeovers() == hands, "the person took over while Skyfall was typing, so it stopped; look at the text before going on");
        send(&typed(part))?;
        std::thread::sleep(Duration::from_millis(1));
        settle(target)?;
    }
    Ok(())
}

/// SendInput's 0..65536 range spans the virtual desktop; rounding up lands on the exact pixel.
fn normalize(p: i32, origin: i32, size: i32) -> i32 { (((p - origin) as i64 * 65536 + size as i64 - 1) / size as i64) as i32 }

fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

pub fn move_to(x: i32, y: i32, permit: &Permit) -> Result<bool> {
    permit.check()?;
    glide(x, y)
}
fn on_screen(x: i32, y: i32) -> bool { !unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) }.is_invalid() }
fn glide(x: i32, y: i32) -> Result<bool> {
    ensure!(on_screen(x, y), "({x}, {y}) is outside every screen");
    let m = |i| unsafe { GetSystemMetrics(i) };
    let nx = normalize(x, m(SM_XVIRTUALSCREEN), m(SM_CXVIRTUALSCREEN));
    let ny = normalize(y, m(SM_YVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN));
    send(&[mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, nx, ny, 0)])?;
    Ok(crate::poll(Duration::from_millis(100), || cursor() == (x, y)))
}

pub fn window_at(x: i32, y: i32) -> HWND { win::root(unsafe { WindowFromPoint(POINT { x, y }) }) }

fn ensure_point(x: i32, y: i32) -> Result<()> { win::ensure_controllable(window_at(x, y)) }

fn button_vk(b: MouseButton, swapped: bool) -> u16 {
    match (b, swapped) {
        (MouseButton::Left, false) | (MouseButton::Right, true) => VK_LBUTTON.0,
        (MouseButton::Right, false) | (MouseButton::Left, true) => VK_RBUTTON.0,
        (MouseButton::Middle, _) => VK_MBUTTON.0,
    }
}

fn physical(b: MouseButton) -> u16 { button_vk(b, unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0) }

pub fn click(x: i32, y: i32, button: MouseButton, count: u8, permit: &Permit) -> Result<()> {
    ensure_point(x, y)?;
    let target = window_at(x, y);
    wait_for_free_modifiers(permit)?;
    ensure!(move_to(x, y, permit)?, "the pointer did not reach ({x}, {y}), so nothing was clicked");
    let _guard = Release;
    let vk = physical(button);
    for _ in 0..count.clamp(1, 3) {
        permit.check()?;
        ensure!(window_at(x, y) == target, "another window came to that place, so it was not clicked; look again");
        down(vk, permit)?;
        up(vk);
    }
    handled(window_at(x, y));
    Ok(())
}

/// The middle of the front window, or a free spot in it when one of its app's own pop-ups lies there and would swallow the wheel.
/// Any other point is left alone: it was chosen on purpose.
pub fn beside_popup(x: i32, y: i32) -> (i32, i32) {
    let (front, there) = (win::foreground(), window_at(x, y));
    let r = win::frame(front);
    let (cx, cy) = r.center();
    if there == front || win::pid_of(there) != win::pid_of(front) || (cx - x).abs().max((cy - y).abs()) > 10 { return (x, y); }
    [(50, 80), (25, 50), (75, 50), (25, 80), (75, 80), (10, 50), (90, 50), (10, 90), (90, 90)].map(|(h, v)| (r.x + r.w * h / 100, r.y + r.h * v / 100))
        .into_iter().find(|(x, y)| window_at(*x, *y) == front).unwrap_or((x, y))
}

/// Wheel notches: positive `dy` scrolls down, positive `dx` scrolls right. `gap` is the time after every five.
pub fn scroll(x: i32, y: i32, dx: i32, dy: i32, gap: Duration, permit: &Permit) -> Result<()> {
    ensure_point(x, y)?;
    wait_for_free_modifiers(permit)?;
    ensure!(move_to(x, y, permit)?, "the pointer did not reach ({x}, {y})");
    for (n, flag, sign) in [(dy, MOUSEEVENTF_WHEEL, -1), (dx, MOUSEEVENTF_HWHEEL, 1)] {
        // Single notches, because some apps ignore the size of a bigger one; in small batches so that it can be stopped.
        for batch in vec![mouse(flag, 0, 0, 120 * n.signum() * sign); n.unsigned_abs().min(100) as usize].chunks(5) {
            permit.check()?;
            send(batch)?;
            std::thread::sleep(gap);
        }
    }
    Ok(())
}

/// How many pixels a wheel notch moves a page in this Chromium window; None if the wheel turns whole pages.
pub fn notch(h: HWND) -> Option<f64> {
    let mut lines = 3u32;
    unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, Some((&raw mut lines).cast()), Default::default()) }.ok()?;
    // 100 for the usual 3 lines, on a screen that is not enlarged. Zooming the page does not change it.
    (1..=100).contains(&lines).then(|| f64::from(lines) * 100.0 / 3.0 * f64::from(unsafe { GetDpiForWindow(h) }) / 96.0)
}

pub fn drag(from: (i32, i32), to: (i32, i32), permit: &Permit) -> Result<()> {
    ensure_point(from.0, from.1)?;
    ensure_point(to.0, to.1)?;
    wait_for_free_modifiers(permit)?;
    ensure!(move_to(from.0, from.1, permit)?, "the pointer did not reach the start of the drag");
    let _guard = Release;
    let vk = physical(MouseButton::Left);
    permit.check()?;
    ensure_point(from.0, from.1)?;
    down(vk, permit)?;
    let r = carry(from, to, permit);
    // Letting go here would drop it wherever the pointer is. Esc takes a drag back.
    if r.is_err() { let _ = send(&[event(VK_ESCAPE.0, true), event(VK_ESCAPE.0, false)]); std::thread::sleep(Duration::from_millis(15)); }
    r?;
    up(vk);
    Ok(())
}
/// Moves what the button holds, without letting go.
fn carry(from: (i32, i32), to: (i32, i32), permit: &Permit) -> Result<()> {
    const STEPS: i32 = 10;
    for i in 1..=STEPS {
        std::thread::sleep(Duration::from_millis(2));
        permit.alive()?;
        let (x, y) = (from.0 + (to.0 - from.0) * i / STEPS, from.1 + (to.1 - from.1) * i / STEPS);
        // Between two screens of different height the straight way leads outside for a moment.
        if i == STEPS { ensure!(glide(x, y)?, "the pointer did not reach the end of the drag, so it was taken back"); } else if on_screen(x, y) { glide(x, y)?; }
    }
    // The app must have seen the pointer arrive; browsers pass that on to the page a moment later.
    for p in [from, to] { let _ = settle(window_at(p.0, p.1)); }
    std::thread::sleep(Duration::from_millis(15));
    ensure_point(to.0, to.1)?;
    Ok(permit.alive()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_coordinates_land_on_the_exact_pixel() {
        for (origin, size) in [(0, 1920), (-2560, 6400), (-1080, 3521), (0, 1366)] {
            for p in origin..origin + size {
                let n = normalize(p, origin, size) as i64;
                assert_eq!((n * size as i64 / 65536) as i32 + origin, p, "{origin} {size}");
                assert!(n <= 65535);
            }
        }
    }

    #[test]
    fn typing_is_split_at_enter_tab_and_length() {
        assert_eq!(parts("नमस्ते\tab\n\ncdefg", 3).collect::<Vec<_>>(), ["नमस", "्ते", "\t", "ab\n", "\n", "cde", "fg"]);
        assert_eq!(parts("", 3).count(), 0);
    }

    #[test]
    fn only_browser_engines_get_many_characters_at_once() {
        for (window, focused) in [("Chrome_WidgetWin_1", ""), ("MozillaWindowClass", ""), ("TeamsWebView", "Chrome_WidgetWin_1")] { assert_eq!(batch(window, focused), 24, "{window}"); }
        for (window, focused) in [("OpusApp", "_WwG"), ("XLMAIN", "EXCEL7"), ("WinUIDesktopWin32WindowClass", "")] { assert_eq!(batch(window, focused), 1, "{window}"); }
    }

    #[test]
    fn shortcuts_parse() {
        assert_eq!(parse_shortcut("Ctrl+Alt+Backspace").unwrap(), (MOD_CONTROL | MOD_ALT, VK_BACK.0 as u32));
        assert_eq!(parse_shortcut("win + shift + F12").unwrap(), (MOD_WIN | MOD_SHIFT, VK_F12.0 as u32));
        assert_eq!(parse_shortcut("F9").unwrap().1, VK_F9.0 as u32);
        for bad in ["", "Ctrl", "Ctrl+Alt", "A", "Shift+A", "Ctrl+A+B", "Ctrl+Nope", "Ctrl++"] { assert!(parse_shortcut(bad).is_err(), "{bad}"); }
    }

    #[test]
    fn keys_and_swapped_buttons() {
        assert_eq!(keys_for("T").unwrap(), [b'T' as u16]);
        assert_eq!(keys_for("f24").unwrap(), [VK_F24.0]);
        assert!(keys_for("f25").is_err() && keys_for("").is_err());
        assert!(extended(VK_LEFT.0) && !extended(VK_SPACE.0) && !extended(VK_CONTROL.0));
        assert_eq!(button_vk(MouseButton::Left, true), VK_RBUTTON.0);
        assert_eq!(button_vk(MouseButton::Right, true), VK_LBUTTON.0);
    }

    #[test]
    fn cancelled_permit_sends_nothing() {
        let g = skyfall_core::Gate::new();
        let p = g.permit();
        g.cancel_all();
        assert!(down(VK_F24.0, &p).unwrap_err().is::<skyfall_core::Halt>());
        release_all();
        assert!(!HELD[VK_F24.0 as usize].load(SeqCst));
    }
}
