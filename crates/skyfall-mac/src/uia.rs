//! What `scene`, which is shared with Windows, needs of the Accessibility API: whole windows, numbered, and word of their changes.
pub use crate::ax::Book;
use crate::{ax::{self, Ax}, win};
use anyhow::{Result, ensure};
use objc2_application_services::{AXError, AXObserver, AXUIElement};
use objc2_core_foundation::{CFRetained, CFRunLoop, CFString, kCFRunLoopDefaultMode};
use skyfall_core::{Rect, UiElement, lock};
use std::{ffi::c_void, panic::{AssertUnwindSafe, catch_unwind}, ptr::NonNull, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::SeqCst}}, time::Duration};

pub type Row = (UiElement, Ax);
/// Told about every change in the followed window. The flag says whether its silence can be trusted to mean that nothing changed.
pub type Signal = Arc<dyn Fn(bool) + Send + Sync>;

const NEWS: [&str; 17] = ["AXFocusedUIElementChanged", "AXFocusedWindowChanged", "AXValueChanged", "AXCreated", "AXTitleChanged", "AXLayoutChanged", "AXSelectedChildrenChanged", "AXSelectedRowsChanged", "AXRowCountChanged", "AXRowExpanded", "AXRowCollapsed", "AXMenuOpened", "AXMenuClosed", "AXWindowResized", "AXSheetCreated", "AXLoadComplete", "AXLiveRegionChanged"];

pub struct Uia { pub book: Book, over: Mutex<Option<Arc<AtomicBool>>> }

impl Uia {
    pub fn new(book: Book) -> Self { Self { book, over: Mutex::default() } }

    pub fn inspect(&self, hwnd: i64) -> Result<Vec<Row>> { read(&self.book, hwnd) }
    /// The window of a browser without its page, and where that belongs.
    pub fn frame(&self, hwnd: i64, _: Rect) -> Result<(Vec<Row>, usize)> {
        let mut rows = self.inspect(hwnd)?;
        let Some(at) = rows.iter().position(|r| r.0.role == "document") else { let n = rows.len(); return Ok((rows, n)) };
        let depth = rows[at].0.depth;
        let end = rows[at + 1..].iter().position(|r| r.0.depth <= depth).map_or(rows.len(), |n| at + 1 + n);
        rows.drain(at..end);
        Ok((rows, at))
    }

    /// Ends following the window before.
    pub fn follow(&self, target: Option<(i64, Signal)>) -> Result<()> {
        if let Some(o) = lock(&self.over).take() { o.store(true, SeqCst); }
        let Some((hwnd, signal)) = target else { return Ok(()) };
        let (pid, over) = (win::open(hwnd)?.pid(), Arc::<AtomicBool>::default());
        *lock(&self.over) = Some(over.clone());
        std::thread::Builder::new().name("skyfall-news".into()).spawn(move || if let Err(e) = listen(pid, &signal, &over) { tracing::debug!("no news from the window: {e:#}") })?;
        Ok(())
    }
}
pub fn read(book: &Book, hwnd: i64) -> Result<Vec<Row>> {
    let w = win::open(hwnd)?;
    let mut rows = ax::read(&w, win::editor(&win::app_of(w.pid())), Duration::MAX);
    book.number(hwnd, &mut rows);
    Ok(rows)
}
impl Drop for Uia { fn drop(&mut self) { let _ = self.follow(None); } }

unsafe extern "C-unwind" fn on_news(_: NonNull<AXObserver>, _: NonNull<AXUIElement>, _: NonNull<CFString>, signal: *mut c_void) {
    // `listen` keeps the signal for as long as the observer lives. Apps often tell less than what changes, so their silence proves nothing.
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe { (*signal.cast::<Signal>())(false) }));
}

fn listen(pid: i32, signal: &Signal, over: &AtomicBool) -> Result<()> {
    let mut o = std::ptr::null_mut();
    let r = unsafe { AXObserver::create(pid, Some(on_news), NonNull::from(&mut o)) };
    let Some(o) = NonNull::new(o).filter(|_| r == AXError::Success) else { anyhow::bail!("macOS refused it ({})", r.0) };
    let (o, app) = (unsafe { CFRetained::from_raw(o) }, Ax::app(pid));
    let heard = NEWS.iter().filter(|n| unsafe { o.add_notification(app.element(), &CFString::from_str(n), std::ptr::from_ref(signal).cast_mut().cast()) } == AXError::Success).count();
    ensure!(heard > 0, "the app tells nothing");
    let Some(here) = CFRunLoop::current() else { return Ok(()) };
    let source = unsafe { o.run_loop_source() };
    here.add_source(Some(&source), unsafe { kCFRunLoopDefaultMode });
    while !over.load(SeqCst) { CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, 0.5, false); }
    here.remove_source(Some(&source), unsafe { kCFRunLoopDefaultMode });
    Ok(())
}
