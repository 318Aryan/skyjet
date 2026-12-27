//! The emergency-stop shortcut, on its own OS thread that shares nothing with the rest of Skyfall.
use crate::input::parse_shortcut;
use anyhow::{Result, anyhow};
use std::{panic::{AssertUnwindSafe, catch_unwind}, sync::mpsc::{Receiver, Sender, channel}, thread::JoinHandle};
use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL},
    UI::{Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey}, WindowsAndMessaging::*},
};

/// Dropping it unregisters the shortcut.
pub struct StopThread { thread: u32, jobs: Sender<(String, Sender<Result<()>>)>, handle: Option<JoinHandle<()>> }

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

pub fn spawn_stop_thread(shortcut: &str, on_stop: impl Fn() + Send + 'static) -> Result<StopThread> {
    let (jobs, rx): (_, Receiver<(String, Sender<Result<()>>)>) = channel();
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
