//! Which windows were in front, and whether the person is touching the mouse or keyboard.
use skyfall_core::lock;
use crate::input::TAG;
use anyhow::Result;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex, OnceLock, atomic::{AtomicU32, Ordering::SeqCst}, mpsc::channel},
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST},
    UI::{Accessibility::{HWINEVENTHOOK, SetWinEventHook}, Input::{KeyboardAndMouse::*, *}, WindowsAndMessaging::*},
};
use windows::core::w;

/// Newest last, no duplicates.
static HISTORY: Mutex<Vec<i64>> = Mutex::new(Vec::new());

fn remember(history: &mut Vec<i64>, h: i64) {
    history.retain(|x| *x != h);
    history.push(h);
    if history.len() > 64 { history.remove(0); }
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    if !h.is_invalid() { remember(&mut lock(&HISTORY), h.0 as i64); }
}

/// Handles of recent foreground windows, newest first. They may be closed or not be user windows.
pub fn foreground_history() -> Vec<i64> {
    lock(&HISTORY).iter().rev().copied().collect()
}

fn pump() {
    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 { unsafe { DispatchMessageW(&msg) }; }
}

/// Starts recording foreground changes for the life of the process.
pub(crate) fn start_history() -> Result<()> {
    static STARTED: Mutex<bool> = Mutex::new(false);
    let mut started = lock(&STARTED);
    if *started { return Ok(()); }
    let (tx, rx) = channel();
    std::thread::Builder::new().name("skyfall-foreground".into()).spawn(move || {
        let hook = unsafe {
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
        };
        let _ = tx.send(!hook.is_invalid());
        if !hook.is_invalid() { pump(); }
    })?;
    anyhow::ensure!(rx.recv()?, "could not watch the foreground window");
    // Whatever is already open, so that the first "previous window" works.
    let mut history = lock(&HISTORY);
    for w in crate::win::list().iter().rev().filter(|w| !w.minimized) { remember(&mut history, w.hwnd); }
    *started = true;
    Ok(())
}

/// How the person took over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch { Mouse, /** Turns what is under the pointer, which is no reason to let go. */ Wheel, Key, Esc, /** `quiet`: how long the mouse and keyboard had rested before it. */ Tab { quiet: Option<Duration> } }

type Listener = Box<dyn Fn(Touch) + Send + Sync>;

#[derive(Default)]
struct Shared {
    last: Mutex<Option<Instant>>,
    /// The same without keys typed into Skyjet itself, which change nothing in the user's windows.
    outside: Mutex<Option<Instant>>,
    keys: AtomicU32,
    listener: OnceLock<Listener>,
    /// Modifiers and key of Skyjet's own shortcuts.
    own: Mutex<Vec<(u32, u32)>>,
}

impl Shared {
    fn note(&self, touch: Touch, now: Instant, in_ours: bool) {
        // The wheel turns whatever is under the pointer.
        if matches!(touch, Touch::Mouse | Touch::Wheel) || !in_ours { *lock(&self.outside) = Some(now); }
        if touch == Touch::Wheel { return; }
        *lock(&self.last) = Some(now);
        if touch != Touch::Mouse { self.keys.fetch_add(1, SeqCst); }
    }
}

/// Net movement in mouse counts that means a hand is steering, about 5 mm with an ordinary mouse. A nudge is less, and a knock on the desk mostly cancels itself out.
const STEER: i32 = 150;
/// Movement with a longer gap than this starts counting afresh.
const REST: Duration = Duration::from_millis(200);
const TELL_EVERY: Duration = Duration::from_millis(100);

/// Decides what counts as the person taking over. Looks at a key only to skip modifiers and Skyjet's own shortcuts, and to know Esc and Tab.
#[derive(Default)]
struct Judge { moved: (i32, i32), at: Option<Instant>, steering: bool, absolute: Option<(i32, i32)>, own_key: u16, down: u16 }

impl Judge {
    /// Touchpads report no device, just like injected input, so for the mouse only our tag tells the two apart.
    fn mouse(&mut self, m: &RAWMOUSE, now: Instant) -> bool {
        if m.ulExtraInformation as usize == TAG { return false; }
        if self.at.replace(now).is_none_or(|t| now - t > REST) { (self.moved, self.steering, self.absolute) = ((0, 0), false, None); }
        let (mut x, mut y) = (m.lLastX, m.lLastY);
        if m.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 != 0 {
            // Touch screens and remote sessions send positions on a 0..65535 scale; about 1/32 of that is a pixel.
            let before = self.absolute.replace((x, y)).unwrap_or((x, y));
            (x, y) = ((x - before.0) / 32, (y - before.1) / 32);
        }
        self.moved = (self.moved.0.saturating_add(x), self.moved.1.saturating_add(y));
        self.steering |= self.moved.0.saturating_abs().max(self.moved.1.saturating_abs()) >= STEER;
        self.steering || u32::from(unsafe { m.Anonymous.Anonymous.usButtonFlags }) & !(RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL) != 0
    }

    fn key(&mut self, k: &RAWKEYBOARD, own: &[(u32, u32)], modifiers: impl Fn() -> u32) -> bool {
        let up = k.Flags & RI_KEY_BREAK as u16 != 0;
        if up && k.VKey == self.own_key { self.own_key = 0; }
        if up || k.VKey == 0xFF || matches!(VIRTUAL_KEY(k.VKey), VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN) { return false; }
        // Kept until the key goes up: it still repeats when the modifiers are let go first.
        if own.contains(&(modifiers(), k.VKey.into())) { self.own_key = k.VKey; }
        k.VKey != self.own_key
    }
    /// The first press of a key alone, not its repeats while it is held.
    fn fresh(&mut self, k: &RAWKEYBOARD, modifiers: impl Fn() -> u32) -> bool {
        let up = k.Flags & RI_KEY_BREAK as u16 != 0;
        let again = std::mem::replace(&mut self.down, if up { 0 } else { k.VKey }) == k.VKey;
        !up && !again && modifiers() == 0
    }
}

fn modifiers() -> u32 {
    let held = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0.into()) } < 0;
    [(MOD_SHIFT, held(VK_SHIFT)), (MOD_CONTROL, held(VK_CONTROL)), (MOD_ALT, held(VK_MENU)), (MOD_WIN, held(VK_LWIN) || held(VK_RWIN))]
        .iter().filter(|(_, on)| *on).fold(0, |all, (m, _)| all | m.0)
}

fn read(msg: &MSG, judge: &mut Judge, shared: &Shared) -> Option<Touch> {
    if msg.message != WM_INPUT { return None; }
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let n = unsafe { GetRawInputData(HRAWINPUT(msg.lParam.0 as _), RID_INPUT, Some((&raw mut raw).cast()), &mut size, size_of::<RAWINPUTHEADER>() as u32) };
    if n == u32::MAX { return None; }
    unsafe {
        if raw.header.dwType == RIM_TYPEMOUSE.0 { let m = &raw.data.mouse;
            let wheel = m.ulExtraInformation as usize != TAG && u32::from(m.Anonymous.Anonymous.usButtonFlags) & (RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL) != 0;
            return if judge.mouse(m, Instant::now()) { Some(Touch::Mouse) } else { wheel.then_some(Touch::Wheel) };
        }
        // A key without a device was sent by a program.
        let real = raw.header.dwType == RIM_TYPEKEYBOARD.0 && !raw.header.hDevice.is_invalid();
        if !real { return None; }
        let k = &raw.data.keyboard;
        let (fresh, counts) = (judge.fresh(k, modifiers), judge.key(k, &lock(&shared.own), modifiers));
        counts.then(|| match VIRTUAL_KEY(k.VKey) {
            VK_ESCAPE if fresh => Touch::Esc,
            VK_TAB if fresh => Touch::Tab { quiet: lock(&shared.last).map(|t| t.elapsed()) },
            _ => Touch::Key,
        })
    }
}

/// Registers this thread for a copy of all mouse and keyboard input.
fn register() -> Result<()> {
    unsafe {
        let window = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None)?;
        let device = |usage| RAWINPUTDEVICE { usUsagePage: 1, usUsage: usage, dwFlags: RIDEV_INPUTSINK, hwndTarget: window };
        RegisterRawInputDevices(&[device(2), device(6)], size_of::<RAWINPUTDEVICE>() as u32)?;
    }
    Ok(())
}

/// Notices physical input. Raw input rather than a low-level hook: Windows hands us a copy and never
/// waits for this thread, so a busy Skyjet cannot make the person's own mouse or keyboard lag.
/// Windows keeps one such registration per process, so there must be only one of these.
pub struct UserInput { thread: u32, handle: Option<JoinHandle<()>>, shared: Arc<Shared> }

impl UserInput {
    pub fn watch() -> Result<Self> {
        let shared = Arc::<Shared>::default();
        let theirs = shared.clone();
        let (tx, rx) = channel();
        let handle = std::thread::Builder::new().name("skyfall-takeover".into()).spawn(move || {
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
            let ready = register();
            let ok = ready.is_ok();
            let _ = tx.send(ready.map(|()| unsafe { GetCurrentThreadId() }));
            if ok { listen(&theirs); }
        })?;
        Ok(Self { thread: rx.recv()??, handle: Some(handle), shared })
    }

    /// When the person last used the mouse or keyboard, since `watch`.
    pub fn last(&self) -> Option<Instant> { *lock(&self.shared.last) }
    /// When something the person did may last have changed a window of theirs.
    pub fn outside(&self) -> Option<Instant> { *lock(&self.shared.outside) }
    /// Counts the person's key presses.
    pub fn keys(&self) -> u32 { self.shared.keys.load(SeqCst) }
    /// Only the first listener is kept.
    pub(crate) fn listen(&self, f: impl Fn(Touch) + Send + Sync + 'static) { let _ = self.shared.listener.set(Box::new(f)); }
    pub(crate) fn set_own(&self, shortcuts: Vec<(u32, u32)>) { *lock(&self.shared.own) = shortcuts; }
}

fn listen(shared: &Shared) {
    let (mut judge, mut msg, mut told) = (Judge::default(), MSG::default(), None::<Instant>);
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        loop {
            if msg.message == WM_QUIT { return; }
            if let Some(touch) = read(&msg, &mut judge, shared) {
                let now = Instant::now();
                shared.note(touch, now, crate::win::pid_of(unsafe { GetForegroundWindow() }) == std::process::id());
                if touch != Touch::Wheel && let Some(f) = shared.listener.get() && (matches!(touch, Touch::Esc | Touch::Tab { .. }) || told.is_none_or(|t| now - t > TELL_EVERY)) {
                    told = Some(now);
                    let _ = catch_unwind(AssertUnwindSafe(|| f(touch)));
                }
            }
            // Windows frees the input data here.
            unsafe { DispatchMessageW(&msg) };
            if !unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() { break; }
        }
        // A gaming mouse reports 1000 times a second; handling those in batches keeps this thread cheap.
        std::thread::sleep(Duration::from_millis(4));
    }
}

impl Drop for UserInput {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(h) = self.handle.take() { let _ = h.join(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mouse(x: i32, extra: usize, buttons: u16) -> RAWMOUSE {
        let mut m = RAWMOUSE { lLastX: x, ulExtraInformation: extra as u32, ..Default::default() };
        m.Anonymous.Anonymous.usButtonFlags = buttons;
        m
    }

    #[test]
    fn a_steered_mouse_counts_but_a_knock_or_our_own_input_does_not() {
        let (mut j, t) = (Judge::default(), Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        assert!(!j.mouse(&mouse(500, TAG, 1), at(0)), "our own");
        for (i, x) in [12, -9, 15, -14, 6].into_iter().enumerate() { assert!(!j.mouse(&mouse(x, 0, 0), at(i as u64 * 8)), "a knock"); }
        assert!(!j.mouse(&mouse(120, 0, 0), at(1000)) && !j.mouse(&mouse(120, 0, 0), at(2000)), "two nudges far apart");
        assert!(j.mouse(&mouse(40, 0, 0), at(2008)) && j.mouse(&mouse(-30, 0, 0), at(2016)), "steering goes on until the hand rests");
        assert!(!j.mouse(&mouse(1, 0, 0), at(3000)) && j.mouse(&mouse(0, 0, 1), at(4000)), "a button at once");
        assert!(!j.mouse(&mouse(0, 0, RI_MOUSE_WHEEL as u16), at(4500)), "the wheel is no takeover");
        let touch = |x| RAWMOUSE { usFlags: MOUSE_MOVE_ABSOLUTE, ..mouse(x, 0, 0) };
        assert!(!j.mouse(&touch(30_000), at(5000)) && !j.mouse(&touch(30_100), at(5008)) && j.mouse(&touch(36_000), at(5016)));
    }

    #[test]
    fn typing_into_skyfall_leaves_the_users_windows_as_they_were() {
        let (s, t) = (Shared::default(), Instant::now());
        s.note(Touch::Key, t, false);
        let later = t + Duration::from_millis(5);
        s.note(Touch::Key, later, true);
        assert_eq!((*lock(&s.last), *lock(&s.outside), s.keys.load(SeqCst)), (Some(later), Some(t), 2));
        s.note(Touch::Mouse, later, true);
        assert_eq!(*lock(&s.outside), Some(later));
        let wheel = later + Duration::from_millis(5);
        s.note(Touch::Wheel, wheel, false);
        assert_eq!((*lock(&s.last), *lock(&s.outside)), (Some(later), Some(wheel)), "what is under the pointer moved, but nobody took over");
    }

    #[test]
    fn a_held_key_is_one_press() {
        let mut j = Judge::default();
        let mut key = |vk: VIRTUAL_KEY, up: u16, held: u32| j.fresh(&RAWKEYBOARD { VKey: vk.0, Flags: up, ..Default::default() }, || held);
        assert!(key(VK_ESCAPE, 0, 0) && !key(VK_ESCAPE, 0, 0) && !key(VK_ESCAPE, 1, 0) && key(VK_ESCAPE, 0, 0));
        assert!(!key(VK_TAB, 0, MOD_ALT.0), "Alt+Tab is no Tab");
    }

    #[test]
    fn keys_count_except_modifiers_and_our_own_shortcuts() {
        let mut j = Judge::default();
        let own = [(MOD_CONTROL.0, VK_SPACE.0 as u32)];
        let mut key = |vk: VIRTUAL_KEY, up: u16, held: u32| j.key(&RAWKEYBOARD { VKey: vk.0, Flags: up, ..Default::default() }, &own, || held);
        assert!(key(VK_A, 0, 0) && !key(VK_A, 1, 0) && !key(VK_CONTROL, 0, 2));
        assert!(!key(VK_SPACE, 0, 2) && !key(VK_SPACE, 0, 0), "held on after letting go of Ctrl");
        assert!(!key(VK_SPACE, 1, 0) && key(VK_SPACE, 0, 0) && key(VK_SPACE, 0, 6));
    }

    #[test]
    fn history_is_unique_newest_last_and_bounded() {
        let mut h = vec![];
        for x in [1, 2, 3, 1] { remember(&mut h, x); }
        assert_eq!(h, [2, 3, 1]);
        for x in 10..200 { remember(&mut h, x); }
        assert_eq!((h.len(), h[63]), (64, 199));
    }
}
