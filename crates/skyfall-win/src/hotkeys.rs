//! The emergency-stop shortcut, on its own OS thread that shares nothing with the rest of Skyfall.
use crate::input::parse_shortcut;
use anyhow::{Result, anyhow};
use std::{panic::{AssertUnwindSafe, catch_unwind}, sync::mpsc::{Receiver, Sender, channel}, thread::JoinHandle};
use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL},
    UI::{Input::KeyboardAndMouse::{MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey}, WindowsAndMessaging::*},
};

/// Dropping it unregisters the shortcut.
pub struct StopThread { thread: u32, jobs: Sender<Job>, handle: Option<JoinHandle<()>> }

impl StopThread {
    /// Switches to another shortcut. If that fails, the old one stays active.
    pub fn set_shortcut(&self, shortcut: &str) -> Result<()> {
        let (tx, rx) = channel();
        self.jobs.send((shortcut.into(), tx))?;
        unsafe { PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0)) }?;
        rx.recv()?
    }
}

impl Drop for StopThread {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(h) = self.handle.take() { let _ = h.join(); }
    }
}

/// Do two shortcuts use the same keys, however they are written?
pub fn same_keys(a: &str, b: &str) -> bool {
    matches!((parse_shortcut(a), parse_shortcut(b)), (Ok(a), Ok(b)) if (a.0.0, a.1) == (b.0.0, b.1))
}

/// Why these keys must not become a global shortcut even when Windows would allow it.
pub fn unsuitable(keys: &str) -> Option<String> {
    let (mods, vk) = match parse_shortcut(keys) { Ok(k) => k, Err(e) => return Some(e.to_string()) };
    const WINDOWS: [&str; 8] = ["Alt+Tab", "Alt+Escape", "Alt+F4", "Alt+Space", "Ctrl+Escape", "Ctrl+Shift+Escape", "Ctrl+Alt+Delete", "Super+L"];
    if WINDOWS.iter().any(|w| same_keys(w, keys)) { return Some(format!("{keys} belongs to Windows")); }
    let typed = (0x30..=0x5A).contains(&vk);
    (typed && mods == MOD_CONTROL).then(|| format!("{keys} is used inside many apps and would stop working there. Add Alt or Shift"))
}

type Combo = (i32, u32, u32);

fn register(shortcut: &str, old: Option<Combo>) -> Result<Combo> {
    let (mods, vk) = parse_shortcut(shortcut)?;
    if let Some(o) = old && (o.1, o.2) == (mods.0, vk) { return Ok(o); }
    let id = old.map_or(1, |o| 3 - o.0);
    unsafe { RegisterHotKey(None, id, mods | MOD_NOREPEAT, vk) }
        .map_err(|e| anyhow!("could not register the stop shortcut {shortcut}: {}", e.message()))?;
    if let Some(o) = old { let _ = unsafe { UnregisterHotKey(None, o.0) }; }
    Ok((id, mods.0, vk))
}

/// New keys for the running thread, and where to report whether Windows accepted them.
type Job = (String, Sender<Result<()>>);

pub fn spawn_stop_thread(shortcut: &str, on_stop: impl Fn() + Send + 'static) -> Result<StopThread> {
    let (jobs, rx): (_, Receiver<Job>) = channel();
    let (ready, started) = channel();
    let first = shortcut.to_owned();
    let handle = std::thread::Builder::new().name("skyfall-stop".into()).spawn(move || {
        let mut msg = MSG::default();
        // The first registration also creates the message queue that later posts need.
        let mut combo = match register(&first, None) {
            Ok(c) => c,
            Err(e) => { let _ = ready.send(Err(e)); return; }
        };
        unsafe {
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            let _ = ready.send(Ok(GetCurrentThreadId()));
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                match msg.message {
                    // A panic in the callback must not cost the user the stop key.
                    WM_HOTKEY => { let _ = catch_unwind(AssertUnwindSafe(&on_stop)); }
                    WM_APP => while let Ok((s, reply)) = rx.try_recv() {
                        let _ = reply.send(register(&s, Some(combo)).map(|c| combo = c));
                    },
                    _ => {}
                }
            }
            let _ = UnregisterHotKey(None, combo.0);
        }
    })?;
    let thread = started.recv()??;
    Ok(StopThread { thread, jobs, handle: Some(handle) })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conflicts_are_found_however_they_are_written() {
        assert!(same_keys("Ctrl+Alt+S", "alt+ctrl+s"));
        assert!(!same_keys("Ctrl+Alt+S", "Ctrl+S"));
        for taken in ["Alt+F4", "Super+L", "Ctrl+Alt+Delete", "Ctrl+S", "Ctrl+C", "S", "Ctrl+Alt"] { assert!(unsuitable(taken).is_some(), "{taken}"); }
        for fine in ["Ctrl+Alt+S", "Ctrl+Alt+Space", "Ctrl+Alt+Backspace", "Ctrl+Shift+Space", "F9", "Super+Shift+J"] { assert_eq!(unsuitable(fine), None, "{fine}"); }
    }
}
