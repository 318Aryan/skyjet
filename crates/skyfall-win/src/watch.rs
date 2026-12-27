//! Which windows were in front, and whether the person is touching the mouse or keyboard.
use crate::input::TAG;
use anyhow::Result;
use std::{
    sync::{Mutex, OnceLock, PoisonError, atomic::{AtomicU64, Ordering::Relaxed}, mpsc::channel},
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST},
    UI::{Accessibility::{HWINEVENTHOOK, SetWinEventHook}, WindowsAndMessaging::*},
};

/// Newest last, no duplicates.
static HISTORY: Mutex<Vec<i64>> = Mutex::new(Vec::new());

fn remember(history: &mut Vec<i64>, h: i64) {
    history.retain(|x| *x != h);
    history.push(h);
    if history.len() > 64 { history.remove(0); }
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    if !h.is_invalid() { remember(&mut HISTORY.lock().unwrap_or_else(PoisonError::into_inner), h.0 as i64); }
}

/// Handles of recent foreground windows, newest first. They may be closed or not be user windows.
pub fn foreground_history() -> Vec<i64> {
    HISTORY.lock().unwrap_or_else(PoisonError::into_inner).iter().rev().copied().collect()
}

fn pump() {
    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 { unsafe { DispatchMessageW(&msg) }; }
}

/// Starts recording foreground changes for the life of the process.
pub(crate) fn start_history() -> Result<()> {
    static STARTED: Mutex<bool> = Mutex::new(false);
    let mut started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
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
    let mut history = HISTORY.lock().unwrap_or_else(PoisonError::into_inner);
    for w in crate::win::list().iter().rev().filter(|w| !w.minimized) { remember(&mut history, w.hwnd); }
    *started = true;
    Ok(())
}

static BASE: OnceLock<Instant> = OnceLock::new();
/// Microseconds after `BASE`; 0 means never.
static LAST: AtomicU64 = AtomicU64::new(0);

fn touched() { if let Some(b) = BASE.get() { LAST.store(b.elapsed().as_micros() as u64 + 1, Relaxed); } }

// Both hooks look only at the "injected" flag and our tag, never at which key it was.
unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if !k.flags.contains(LLKHF_INJECTED) && k.dwExtraInfo != TAG { touched(); }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}
unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        let m = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) };
        if m.flags & LLMHF_INJECTED == 0 && m.dwExtraInfo != TAG { touched(); }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Detects physical input while it exists. Keep one at a time, only while Skyfall is acting.
pub struct UserInput { thread: u32, handle: Option<JoinHandle<()>> }

impl UserInput {
    pub fn watch() -> Result<Self> {
        BASE.get_or_init(Instant::now);
        LAST.store(0, Relaxed);
        let (tx, rx) = channel();
        let handle = std::thread::Builder::new().name("skyfall-takeover".into()).spawn(move || unsafe {
            // Windows waits for this thread on every input event, so it must not be starved.
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let hooks = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0)
                .and_then(|k| SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0).inspect_err(|_| { let _ = UnhookWindowsHookEx(k); }).map(|m| [k, m]));
            match hooks {
                Ok(hooks) => {
                    let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
                    let _ = tx.send(Ok(GetCurrentThreadId()));
                    pump();
                    for h in hooks { let _ = UnhookWindowsHookEx(h); }
                }
                Err(e) => { let _ = tx.send(Err(e)); }
            }
        })?;
        Ok(Self { thread: rx.recv()??, handle: Some(handle) })
    }

    /// When the person last used the mouse or keyboard, since `watch`.
    pub fn last(&self) -> Option<Instant> {
        match LAST.load(Relaxed) { 0 => None, us => Some(*BASE.get()? + Duration::from_micros(us - 1)) }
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

    #[test]
    fn only_physical_input_counts() {
        BASE.get_or_init(Instant::now);
        let press = |flags, tag| {
            LAST.store(0, Relaxed);
            let k = KBDLLHOOKSTRUCT { flags, dwExtraInfo: tag, ..Default::default() };
            unsafe { on_key(0, WPARAM(0), LPARAM(&raw const k as isize)) };
            LAST.load(Relaxed) != 0
        };
        assert!(press(KBDLLHOOKSTRUCT_FLAGS(0), 0));
        assert!(!press(LLKHF_INJECTED, 0) && !press(KBDLLHOOKSTRUCT_FLAGS(0), TAG));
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
