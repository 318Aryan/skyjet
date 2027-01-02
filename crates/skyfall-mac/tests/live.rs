//! Uses TextEdit and the browser for real, so it runs only when asked to.
#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    if std::env::var_os("SKYJET_LIVE").is_none() { println!("live: not asked for"); return; }
    let mtm = objc2::MainThreadMarker::new().unwrap();
    let _app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    std::thread::spawn(|| std::process::exit(match std::panic::catch_unwind(mac::run) { Ok(0) => 0, _ => 1 }));
    // Says where it hangs instead of running into the limit of the job.
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(300));
        println!("live: FAIL it hangs");
        let _ = std::process::Command::new("sample").args([&std::process::id().to_string(), "1"]).status();
        std::process::exit(1);
    });
    objc2_core_foundation::CFRunLoop::run();
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2_core_foundation::CGPoint;
    use objc2_core_graphics::*;
    use skyfall_core::*;
    use skyfall_mac::{WinDesktop, hotkeys, watch::Touch};
    use std::{io::{Read, Write}, sync::{Arc, Mutex, atomic::{AtomicU32, Ordering::SeqCst}}, time::{Duration, Instant}};

    fn wait(s: u64, ok: impl Fn() -> bool) -> bool { let t = Instant::now(); while t.elapsed().as_secs() < s { if ok() { return true; } std::thread::sleep(Duration::from_millis(50)); } false }
    /// As a person would: without Skyjet's mark.
    fn press(code: u16, flags: CGEventFlags) {
        let key = |code, down, flags| { let e = CGEvent::new_keyboard_event(None, code, down); CGEvent::set_flags(e.as_deref(), flags); CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref()); };
        if flags.0 != 0 { key(59, true, CGEventFlags::MaskControl); key(58, true, flags); }
        key(code, true, flags); key(code, false, flags);
        if flags.0 != 0 { key(58, false, CGEventFlags::MaskControl); key(59, false, CGEventFlags(0)); }
    }

    /// A page with a password field.
    fn serve() -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/", l.local_addr().unwrap().port());
        std::thread::spawn(move || for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let _ = s.read(&mut [0; 4096]);
            let page = "<title>Skyjet test</title><h1>Test page</h1><label>Name <input id=n></label><label>Password <input type=password id=p value=secret></label><button onclick=\"document.title='Pressed it'\">Show</button>";
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
        });
        url
    }

    pub fn run() -> u32 {
        let failed = AtomicU32::new(0);
        let check = |what: &str, ok: bool, more: String| { println!("live: {} {what} {more}", if ok { "PASS" } else { failed.fetch_add(1, SeqCst); "FAIL" }); ok };
        println!("live: may capture the screen: {}", CGPreflightScreenCaptureAccess());
        let gate = Gate::new();
        let stops = Arc::new(AtomicU32::new(0));
        let d = WinDesktop::new().unwrap();
        let (g, s, d2) = (gate.clone(), stops.clone(), d.clone());
        let _stop = hotkeys::spawn_stop_thread("Ctrl+Alt+Backspace", move || { g.cancel_all(); d2.release_inputs(); s.fetch_add(1, SeqCst); }).unwrap();
        if !check("the emergency stop listens", wait(5, hotkeys::ready), String::new()) { return 1; }
        let touches: Arc<Mutex<Vec<Touch>>> = Arc::default();
        let t = touches.clone();
        d.on_user_input(move |x| t.lock().unwrap().push(x));
        let act = |a: Action| d.execute(&a, &gate.permit());
        let front = || d.context().windows.into_iter().find(|w| w.foreground);
        let keys = |k: &str| act(Action::Hotkey { keys: k.split('+').map(str::to_owned).collect() });
        let show = |r: &anyhow::Result<Outcome>| match r { Ok(o) => format!("{} (verified {})", o.detail, o.verified), Err(e) => format!("{e:#}") };

        let app = d.apps().iter().find(|a| a.name == "TextEdit").cloned().unwrap();
        let r = act(Action::LaunchApp { app_id: app.id, name: app.name });
        check("open TextEdit", r.is_ok(), show(&r));
        std::thread::sleep(Duration::from_secs(2));
        println!("live: windows {:?}", d.context().windows);
        let r = keys("cmd+n");
        let is_note = || front().is_some_and(|w| w.app == "textedit" && w.title.starts_with("Untitled"));
        check("a new document", wait(5, is_note), show(&r));
        let Some(note) = front() else { check("a window in front", false, format!("{:?}", d.context())); return 1 };
        let r = act(Action::TypeText { text: "Hello from Skyjet, नमस्ते 😀.".into() });
        check("type text", r.as_ref().is_ok_and(|o| o.verified), format!("{} {:?}", show(&r), d.focused_element()));
        let rows = d.inspect(note.hwnd).unwrap_or_default();
        let paper = rows.iter().find(|e| e.role == "document").cloned();
        check("read the window", paper.as_ref().is_some_and(|e| e.value.as_deref().is_some_and(|v| v.contains("नमस्ते 😀"))) && rows.iter().any(|e| e.role == "menuitem" && e.name == "File"), format!("{} elements", rows.len()));
        let Some(paper) = paper else { println!("live: {rows:#?}"); return 1 };
        let r = act(Action::SetElementText { hwnd: note.hwnd, element: paper.id, text: "Replaced".into() });
        check("fill an element", r.as_ref().is_ok_and(|o| o.verified), show(&r));
        let r = keys("cmd+a");
        std::thread::sleep(Duration::from_millis(300));
        check("the selection", d.selected_text().ok().flatten().as_deref() == Some("Replaced"), show(&r));
        let (x, y) = paper.rect.center();
        let at = d.element_at(x, y);
        check("the element at a point", at.as_ref().is_ok_and(|e| e.as_ref().is_some_and(|e| e.role == "document")), format!("{at:?}"));
        let r = act(Action::Click { x, y, button: MouseButton::Left, count: 1 });
        std::thread::sleep(Duration::from_millis(300));
        check("click", r.is_ok() && d.selected_text().ok().flatten().is_none(), show(&r));
        let r = act(Action::Scroll { x, y, dx: 0, dy: 3 });
        check("scroll", r.is_ok(), show(&r));
        let seen = touches.lock().unwrap().clone();
        check("own input is no takeover", seen.is_empty(), format!("{seen:?}"));
        for (op, name) in [(WindowOp::SnapLeft, "snap left"), (WindowOp::Maximize, "maximize"), (WindowOp::Restore, "restore"), (WindowOp::Minimize, "minimize")] {
            let r = act(Action::Window { op, hwnd: Some(note.hwnd) });
            check(name, r.as_ref().is_ok_and(|o| o.verified), format!("{} {:?}", show(&r), d.context().windows.iter().map(|w| (w.hwnd, w.rect, w.minimized)).collect::<Vec<_>>()));
        }
        let r = act(Action::FocusWindow { hwnd: note.hwnd, title: note.title.clone() });
        check("bring it back", r.as_ref().is_ok_and(|o| o.verified), show(&r));

        let shot = |t, out: &[String]| d.screenshot(t, 1280, out);
        let all = shot(ShotTarget::Monitor { index: 0 }, &[]);
        check("picture of the screen", all.as_ref().is_ok_and(|s| s.jpeg.len() > 5000 && s.width > 500), all.as_ref().map_or_else(|e| format!("{e:#}"), |s| format!("{}x{}, {} bytes", s.width, s.height, s.jpeg.len())));
        let window = shot(ShotTarget::Window { hwnd: note.hwnd }, &[]);
        check("picture of a window", window.is_ok(), window.as_ref().err().map_or(String::new(), |e| format!("{e:#}")));
        let private = ["textedit".to_string()];
        check("no picture of a private app", shot(ShotTarget::Window { hwnd: note.hwnd }, &private).is_err(), String::new());
        let without = shot(ShotTarget::Monitor { index: 0 }, &private);
        check("a private app is left out of the screen", all.is_ok() && without.as_ref().is_ok_and(|s| s.jpeg != all.as_ref().unwrap().jpeg), without.as_ref().err().map_or(String::new(), |e| format!("{e:#}")));
        if let Some(dir) = std::env::var_os("SKYJET_LIVE_PICTURES") { for (n, s) in [("all", &all), ("window", &window), ("without", &without)] { if let Ok(s) = s { let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{n}.jpg")), &s.jpeg); } } }

        // The stop ends typing in the middle.
        let _ = keys("cmd+a");
        let (d3, permit) = (d.clone(), gate.permit());
        let typing = std::thread::spawn(move || d3.execute(&Action::TypeText { text: "x".repeat(2000) }, &permit));
        std::thread::sleep(Duration::from_millis(700));
        press(51, CGEventFlags::MaskControl | CGEventFlags::MaskAlternate);
        let t = Instant::now();
        let ended = typing.join().unwrap();
        let typed = d.focused_element().ok().flatten().and_then(|e| e.value).map_or(0, |v| v.len());
        check("the emergency stop ends typing", stops.load(SeqCst) == 1 && ended.is_err() && typed < 2000, format!("after {} ms, {typed} characters, {}", t.elapsed().as_millis(), show(&ended)));
        touches.lock().unwrap().clear();
        for i in 0..20 { let e = CGEvent::new_mouse_event(None, CGEventType::MouseMoved, CGPoint { x: 200.0 + 10.0 * f64::from(i), y: 300.0 }, CGMouseButton::Left); CGEvent::set_integer_value_field(e.as_deref(), CGEventField::MouseEventDeltaX, 10); CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref()); std::thread::sleep(Duration::from_millis(10)); }
        press(53, CGEventFlags(0));
        check("a person's mouse and Esc are a takeover", wait(2, || { let t = touches.lock().unwrap(); t.contains(&Touch::Mouse) && t.contains(&Touch::Esc) }), format!("{:?}", touches.lock().unwrap()));

        let url = serve();
        let r = act(Action::OpenUrl { url: url.clone() });
        println!("live: the browser started: {}", show(&r)); // The very first start takes longer than Skyjet waits.
        let slow = Instant::now();
        let r = act(Action::OpenUrl { url });
        check("open a web address", r.as_ref().is_ok_and(|o| o.verified), format!("{} after {} ms, {:?}", show(&r), slow.elapsed().as_millis(), d.context().windows));
        if let Some(w) = front() {
            let find = |role: &str, name: &str| d.inspect(w.hwnd).unwrap_or_default().into_iter().find(|e| e.role == role && e.name.contains(name));
            wait(10, || find("button", "Show").is_some());
            let password = d.inspect(w.hwnd).unwrap_or_default().into_iter().find(|e| e.is_password);
            check("a password field is known and not read", password.as_ref().is_some_and(|p| p.value.is_none()), format!("{} {password:?}", w.app));
            if let Some(p) = &password {
                let r = act(Action::SetElementText { hwnd: w.hwnd, element: p.id, text: "abc".into() });
                check("a password field is not filled", r.is_err(), show(&r));
                let (x, y) = p.rect.center();
                // The policy refuses this click; here it only puts the keyboard there.
                let r = act(Action::Click { x, y, button: MouseButton::Left, count: 1 });
                std::thread::sleep(Duration::from_millis(500));
                let focused = d.focused_element().ok().flatten().is_some_and(|e| e.is_password);
                let typed = act(Action::TypeText { text: "abc".into() });
                check("nothing is typed into a password field", focused && typed.is_err(), format!("{} / {}", show(&r), show(&typed)));
            }
            if let Some(n) = find("edit", "Name") { let r = act(Action::SetElementText { hwnd: w.hwnd, element: n.id, text: "Asha".into() }); check("fill a field of a page", r.as_ref().is_ok_and(|o| o.verified), show(&r)); } else { check("find a field of a page", false, format!("{:#?}", d.inspect(w.hwnd))); }
            if let Some(b) = find("button", "Show") { let r = act(Action::InvokeElement { hwnd: w.hwnd, element: b.id }); check("press a button of a page", r.is_ok() && wait(5, || front().is_some_and(|w| w.title.contains("Pressed it"))), show(&r)); }
        }
        let r = act(Action::Volume { op: VolumeOp::Set(30) });
        println!("live: volume: {}", show(&r));
        let r = act(Action::PreviousWindow);
        check("the window before", front().is_some_and(|w| w.app == "textedit"), show(&r));
        let r = act(Action::Media { op: MediaOp::Play });
        check("what is missing says so", r.as_ref().is_err_and(|e| e.to_string().contains("not available on Mac yet")), show(&r));
        failed.load(SeqCst)
    }
}
