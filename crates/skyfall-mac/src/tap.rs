//! A copy of the person's mouse and keyboard input, on a thread of its own. macOS never waits for it, so it cannot make them lag.
//! It needs the Accessibility permission, and starts by itself within a second of being allowed.
use objc2_application_services::AXIsProcessTrusted;
use objc2_core_foundation::{CFMachPort, CFRunLoop, kCFRunLoopDefaultMode};
use objc2_core_graphics::{CGEvent, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy, CGEventType};
use std::{ffi::c_void, panic::{AssertUnwindSafe, catch_unwind}, ptr::NonNull, sync::{Arc, atomic::{AtomicBool, Ordering::SeqCst}}, time::Duration};

type See = Box<dyn Fn(CGEventType, &CGEvent)>;

/// Ends when dropped.
pub struct Tap { up: Arc<AtomicBool>, done: Arc<AtomicBool> }
impl Tap {
    /// Whether it gets events now.
    pub fn up(&self) -> bool { self.up.load(SeqCst) }
}
impl Drop for Tap { fn drop(&mut self) { self.done.store(true, SeqCst); } }

pub fn mask(types: &[CGEventType]) -> u64 { types.iter().fold(0, |m, t| m | 1 << t.0) }

unsafe extern "C-unwind" fn on_event(_: CGEventTapProxy, kind: CGEventType, event: NonNull<CGEvent>, see: *mut c_void) -> *mut CGEvent {
    if matches!(kind, CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput) {
        // The loop below switches it on again.
        if let Some(l) = CFRunLoop::current() { l.stop(); }
    } else {
        // A panic must not cost the user the stop key. `see` outlives the tap.
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { (*see.cast::<See>())(kind, event.as_ref()) }));
    }
    event.as_ptr()
}

pub fn listen(name: &str, mask: u64, see: impl Fn(CGEventType, &CGEvent) + Send + 'static) -> std::io::Result<Tap> {
    let t = Tap { up: Arc::default(), done: Arc::default() };
    let (up, done) = (t.up.clone(), t.done.clone());
    std::thread::Builder::new().name(name.into()).spawn(move || {
        unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0) };
        let d = done.clone();
        let mut see: See = Box::new(move |k, e| if !d.load(SeqCst) { see(k, e) });
        while !done.load(SeqCst) {
            // Trying without it makes macOS ask for Input Monitoring, which Accessibility includes.
            let port = if !unsafe { AXIsProcessTrusted() } { None } else { unsafe { CGEvent::tap_create(CGEventTapLocation::SessionEventTap, CGEventTapPlacement::HeadInsertEventTap, CGEventTapOptions::ListenOnly, mask, Some(on_event), (&raw mut see).cast()) } };
            if let Some(port) = port {
                run(&port, &up, &done);
                up.store(false, SeqCst);
                port.invalidate();
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    })?;
    Ok(t)
}

/// Until it is over or macOS takes the tap away for good, as when the permission is withdrawn.
fn run(port: &CFMachPort, up: &AtomicBool, done: &AtomicBool) {
    let (Some(source), Some(here)) = (CFMachPort::new_run_loop_source(None, Some(port), 0), CFRunLoop::current()) else { return };
    here.add_source(Some(&source), unsafe { kCFRunLoopDefaultMode });
    while !done.load(SeqCst) {
        if !CGEvent::tap_is_enabled(port) { CGEvent::tap_enable(port, true); }
        let on = CGEvent::tap_is_enabled(port);
        up.store(on, SeqCst);
        if !on { return; }
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, 1.0, false);
    }
}
