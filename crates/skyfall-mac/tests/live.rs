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
        std::thread::sleep(std::time::Duration::from_secs(480));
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
            let page = "<title>Skyjet test</title><h1>Test page</h1><label>Name <input id=n></label><label>Password <input type=password id=p value=secret></label><button onclick=\"document.title='Pressed it'\">Show</button><p><button style=\"font-size:40px\" onclick=\"a.play()\">Sound</button><audio id=a loop onplaying=\"document.title='It plays'\" onpause=\"document.title='It rests'\"></audio><script>let n=480000,b=new Uint8Array(44+n),v=new DataView(b.buffer);'RIFF....WAVEfmt ....................data'.split('').forEach((c,i)=>b[i]=c.charCodeAt());v.setUint32(4,36+n,1);v.setUint32(16,16,1);v.setUint16(20,1,1);v.setUint16(22,1,1);v.setUint32(24,8000,1);v.setUint32(28,8000,1);v.setUint16(32,1,1);v.setUint16(34,8,1);v.setUint32(40,n,1);for(let i=0;i<n;i++)b[44+i]=128+20*Math.sin(i/3);a.src=URL.createObjectURL(new Blob([b],{type:'audio/wav'}))</script>";
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
        });
        url
    }

    /// Width, height, seconds, whether it has sound, and how bright it is at a place (0 to 1 across it) near its start and its end.
    const PLAY: &str = r#"
import AVFoundation
let a = CommandLine.arguments, movie = AVURLAsset(url: URL(fileURLWithPath: a[1]))
let length = try await movie.load(.duration).seconds, track = try await movie.loadTracks(withMediaType: .video)[0], size = try await track.load(.naturalSize)
let sound = try await movie.loadTracks(withMediaType: .audio).count
let g = AVAssetImageGenerator(asset: movie); g.requestedTimeToleranceBefore = .zero; g.requestedTimeToleranceAfter = .zero
var out = "\(Int(size.width)) \(Int(size.height)) \(length) \(sound)"
for t in [0.1, length - 0.1] {
  let i = try await g.image(at: CMTime(seconds: t, preferredTimescale: 600)).image
  let x = Int(Double(a[2])! * Double(i.width)), y = Int(Double(a[3])! * Double(i.height))
  var p = [UInt8](repeating: 0, count: 4)
  let c = CGContext(data: &p, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
  c.draw(i.cropping(to: CGRect(x: x - 4, y: y - 4, width: 8, height: 8))!, in: CGRect(x: 0, y: 0, width: 1, height: 1))
  out += " \((Int(p[0]) + Int(p[1]) + Int(p[2])) / 3)"
}
print(out)
"#;
    fn play(path: &str, (x, y): (f64, f64)) -> Vec<f64> {
        let dir = std::env::temp_dir();
        let (source, tool) = (dir.join("play.swift"), dir.join("play"));
        if !tool.exists() { std::fs::write(&source, PLAY).unwrap(); std::process::Command::new("swiftc").arg("-o").arg(&tool).arg(&source).status().unwrap(); }
        let o = std::process::Command::new(&tool).args([path, &x.to_string(), &y.to_string()]).output().unwrap();
        println!("live: {path} {}{}", String::from_utf8_lossy(&o.stdout).trim(), String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).split_whitespace().filter_map(|n| n.parse().ok()).collect()
    }

    /// Milliseconds of processor time that this process has used.
    fn used() -> f64 {
        let mut u = unsafe { std::mem::zeroed::<libc::rusage>() };
        unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
        let ms = |t: libc::timeval| t.tv_sec as f64 * 1000.0 + f64::from(t.tv_usec) / 1000.0;
        ms(u.ru_utime) + ms(u.ru_stime)
    }
    /// What watching costs while nothing happens. Only tells something in a release build.
    fn cost(d: &Arc<WinDesktop>) {
        let each = |n: u32, f: &dyn Fn()| { let (t, c) = (Instant::now(), used()); for _ in 0..n { f(); } (t.elapsed().as_secs_f64() * 1000.0 / f64::from(n), (used() - c) / f64::from(n)) };
        println!("live: cost: {} windows", d.context().windows.len());
        let (ms, cpu) = each(1, &|| { std::thread::sleep(Duration::from_millis(2100)); d.context(); });
        println!("live: cost: a full list {:.1} ms, {cpu:.1} ms of processor", ms - 2100.0);
        let (ms, cpu) = each(50, &|| { d.context(); });
        println!("live: cost: a list while nothing changes {ms:.2} ms, {cpu:.2} ms of processor");
        let over = |what: &str, f: &dyn Fn()| { let (ms, cpu) = each(1, f); println!("live: cost: {what}: {:.2} % of one core", cpu / ms * 100.0); };
        over("idle", &|| std::thread::sleep(Duration::from_secs(20)));
        over("followed", &|| { let t = Instant::now(); let mut v = 0; while t.elapsed().as_secs() < 20 { v = d.changes(v, &[], Duration::from_secs(5)).map_or(v, |c| c.version); } });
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
        if std::env::var("SKYJET_LIVE").is_ok_and(|v| v == "cost") { cost(&d); return failed.load(SeqCst); }
        let first = front().map(|w| w.hwnd);
        let r = keys("cmd+n");
        let is_note = || front().is_some_and(|w| w.app == "textedit" && w.title.starts_with("Untitled") && Some(w.hwnd) != first);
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

        // What macOS would correct stays as it is meant, also when the last word is ended by a Return of its own, and where only keys work.
        for only_keys in [false, true] {
            skyfall_mac::KEYS_ONLY.store(only_keys, SeqCst);
            let _ = (keys("cmd+a"), keys("backspace"));
            let (text, t) = ("teh Skyjet, recieve\nhallo Skyjet wrold, \"so\"\nSkyjet", Instant::now());
            let r = act(Action::TypeText { text: text.into() });
            let took = t.elapsed().as_millis();
            let now = || d.focused_element().ok().flatten().and_then(|e| e.value).unwrap_or_default();
            check("words are not corrected", r.as_ref().is_ok_and(|o| o.verified) && now() == text, format!("keys only: {only_keys}, {took} ms, {} {:?}", show(&r), now()));
            let _ = keys("enter");
            std::thread::sleep(Duration::from_millis(700));
            check("nor by the Return after them", now().trim_end() == text, format!("keys only: {only_keys}, {:?}", now()));
        }
        skyfall_mac::KEYS_ONLY.store(false, SeqCst);

        // Somebody else changes the window, and waiting for that ends when it happens.
        let t = Instant::now();
        let all = d.context().windows.len();
        println!("live: listing {all} windows took {} ms", t.elapsed().as_millis());
        let was = d.changes(0, &[], Duration::from_secs(5)).unwrap();
        check("the front window is followed", was.front == Some(note.hwnd) && was.elements.iter().any(|e| e.role == "document"), format!("{:?}, {} elements", was.front, was.elements.len()));
        let quiet = d.changes(was.version, &[], Duration::from_millis(1500)).unwrap();
        println!("live: meanwhile {} new, {} changed, {} gone", quiet.added.len(), quiet.changed.len(), quiet.removed.len());
        std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(700)); press(7, CGEventFlags(0)); });
        let t = Instant::now();
        let mut since = quiet.version;
        let told = loop {
            let c = d.changes(since, &[], Duration::from_secs(5)).unwrap();
            if c.changed.iter().any(|e| e.role == "document") || t.elapsed().as_secs() > 8 { break c; }
            since = c.version;
        };
        check("a change is told", told.changed.iter().any(|e| e.role == "document") && t.elapsed().as_millis() > 600, format!("{} ms after waiting began, {:?}", t.elapsed().as_millis(), told.changed.iter().map(|e| (&e.role, &e.value)).collect::<Vec<_>>()));
        // While macOS offers another spelling for a word that was begun, TextEdit opens no file.
        let _ = keys("backspace");
        let hidden = d.changes(0, &["textedit".into()], Duration::from_millis(300)).unwrap();
        check("a private app is not read", hidden.elements.is_empty() && hidden.added.is_empty(), format!("{} elements", hidden.elements.len()));

        let home = std::env::var("HOME").unwrap();
        let (dir, word) = (format!("{home}/Documents/Skyjet trial {}", std::process::id()), format!("zebra{}", std::process::id()));
        let file = format!("{dir}/{word} note.txt");
        let r = act(Action::CreateFolder { path: dir.clone() });
        check("create a folder", r.as_ref().is_ok_and(|o| o.verified), show(&r));
        let r = act(Action::CreateFile { path: file.clone(), text: "One line.".into() });
        check("create a file", r.as_ref().is_ok_and(|o| o.verified), show(&r));
        let t = Instant::now();
        let r = act(Action::SearchFiles { query: word.clone() });
        check("find it by name", r.as_ref().is_ok_and(|o| o.data[0]["path"] == file.as_str()), format!("{} after {} ms", show(&r), t.elapsed().as_millis()));
        let copy = format!("{dir}/copy.txt");
        let r = act(Action::CopyPath { from: file.clone(), to: copy.clone() });
        check("copy it", r.as_ref().is_ok_and(|o| o.verified), show(&r));
        let r = act(Action::MovePath { from: copy.clone(), to: file.clone() });
        check("nothing is written over", r.is_err() && std::path::Path::new(&copy).exists(), show(&r));
        let r = act(Action::DeletePath { path: copy.clone(), permanent: false });
        check("into the Trash", r.as_ref().is_ok_and(|o| o.verified) && !std::path::Path::new(&copy).exists() && std::path::Path::new(&format!("{home}/.Trash/copy.txt")).exists(), show(&r));
        let r = act(Action::OpenPath { path: file });
        // A busy runner may show it later than Skyjet waits. What closes it must not go to the other document.
        let shown = (0..40).any(|_| { std::thread::sleep(Duration::from_millis(250)); d.context().windows.iter().any(|w| w.foreground && w.title.contains("zebra")) });
        check("open a file", r.is_ok() && shown, show(&r));
        let _ = keys("cmd+w");
        let r = act(Action::DeletePath { path: dir.clone(), permanent: true });
        check("delete for good", r.as_ref().is_ok_and(|o| o.verified), show(&r));
        let r = act(Action::DeletePath { path: format!("{home}/Documents"), permanent: false });
        check("the Documents folder is not deleted", r.is_err(), show(&r));
        let _ = act(Action::FocusWindow { hwnd: note.hwnd, title: note.title.clone() });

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

        let screen = d.monitors()[0].rect;
        let t = Instant::now();
        let close = skyfall_mac::view(screen, vec![]);
        check("the screen for a closer look", close.as_ref().is_ok_and(|b| b.starts_with(&[0xFF, 0xD8]) && b.len() > 5000), format!("{:?} bytes after {} ms", close.as_ref().map(Vec::len), t.elapsed().as_millis()));
        check("no closer look with a private app in sight", skyfall_mac::view(screen, private.to_vec()).is_err(), String::new());
        let place = |r: &anyhow::Result<Outcome>| r.as_ref().ok().and_then(|o| o.data["path"].as_str().map(str::to_owned)).unwrap_or_default();
        let record = |target, area, seconds, out: &[String]| d.record(target, area, seconds, out, &gate.permit());
        let at = d.context().windows.into_iter().find(|w| w.hwnd == note.hwnd).map_or(note.rect, |w| w.rect);
        let middle = (f64::from(at.center().0 - screen.x) / f64::from(screen.w), f64::from(at.center().1 - screen.y) / f64::from(screen.h));
        let r = record(ShotTarget::Window { hwnd: note.hwnd }, Some(Rect { h: at.h / 2, ..at }), 0, &[]);
        let png = std::fs::read(place(&r)).unwrap_or_default();
        let number = |i: usize| png.get(i..i + 4).map_or(0, |b| u32::from_be_bytes(b.try_into().unwrap()));
        check("a picture file of a part", r.is_ok() && png.starts_with(b"\x89PNG") && (number(16), number(20)) == (at.w as u32, at.h as u32 / 2), format!("{} {}x{} of {at:?}", show(&r), number(16), number(20)));
        let r = record(ShotTarget::Window { hwnd: note.hwnd }, None, 2, &[]);
        let p = play(&place(&r), (0.5, 0.6));
        check("a recording of a window", p.len() == 6 && (p[0] - f64::from(at.w)).abs() < 3.0 && (p[1] - f64::from(at.h)).abs() < 3.0 && (p[2] - 2.0).abs() < 0.2 && p[3] == 0.0 && p[4] > 200.0 && p[5] > 200.0, show(&r));
        let r = record(ShotTarget::Monitor { index: 0 }, None, 2, &[]);
        let p = play(&place(&r), middle);
        check("a recording of the screen", p.len() == 6 && p[4] > 200.0, show(&r));
        let r = record(ShotTarget::Monitor { index: 0 }, None, 2, &private);
        let p = play(&place(&r), middle);
        check("a private app is black in a recording", p.len() == 6 && p[4] < 20.0 && p[5] < 20.0, show(&r));
        check("no recording of a private app", record(ShotTarget::Window { hwnd: note.hwnd }, None, 1, &private).is_err(), String::new());
        let movies = || std::fs::read_dir(format!("{home}/Movies/Skyjet")).map_or(0, Iterator::count);
        let (had, permit) = (movies(), gate.permit());
        let g = gate.clone();
        std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(1200)); g.cancel_all(); });
        let t = Instant::now();
        let r = d.record(ShotTarget::Monitor { index: 0 }, None, 10, &[], &permit);
        check("the stop ends a recording and leaves no file", r.as_ref().is_err_and(|e| e.is::<Halt>()) && t.elapsed().as_secs() < 3 && movies() == had, format!("after {} ms, {}", t.elapsed().as_millis(), show(&r)));

        // The stop ends typing in the middle.
        let _ = keys("cmd+a");
        let (d3, permit) = (d.clone(), gate.permit());
        let typing = std::thread::spawn(move || d3.execute(&Action::TypeText { text: "word ".repeat(20_000) }, &permit));
        std::thread::sleep(Duration::from_millis(700));
        press(51, CGEventFlags::MaskControl | CGEventFlags::MaskAlternate);
        let t = Instant::now();
        let ended = typing.join().unwrap();
        let typed = d.focused_element().ok().flatten().and_then(|e| e.value).map_or(0, |v| v.len());
        check("the emergency stop ends typing", stops.load(SeqCst) == 1 && ended.is_err() && typed < 100_000, format!("after {} ms, {typed} characters, {}", t.elapsed().as_millis(), show(&ended)));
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
            let r = record(ShotTarget::Monitor { index: 0 }, None, 2, &[]);
            let p = play(&place(&r), (0.5, 0.5));
            check("a recording is black while a password field is in sight", p.len() == 6 && p[4] < 20.0 && p[5] < 20.0 && show(&r).contains("a password field"), show(&r));
            if let Some(n) = find("edit", "Name") { let r = act(Action::SetElementText { hwnd: w.hwnd, element: n.id, text: "Asha".into() }); check("fill a field of a page", r.as_ref().is_ok_and(|o| o.verified), show(&r)); } else { check("find a field of a page", false, format!("{:#?}", d.inspect(w.hwnd))); }
            if let Some(b) = find("button", "Show") { let r = act(Action::InvokeElement { hwnd: w.hwnd, element: b.id }); check("press a button of a page", r.is_ok() && wait(5, || front().is_some_and(|w| w.title.contains("Pressed it"))), show(&r)); }
        }
        if let Some((b, w)) = front().and_then(|w| Some((d.inspect(w.hwnd).ok()?.into_iter().find(|e| e.role == "button" && e.name == "Sound")?, w))) {
            let r = act(Action::Media { op: MediaOp::Pause });
            check("nothing plays, so nothing is paused", r.is_err(), show(&r));
            let mut tune = std::process::Command::new("afplay").arg("/System/Library/Sounds/Submarine.aiff").spawn().unwrap();
            std::thread::sleep(Duration::from_millis(600));
            let r = act(Action::Media { op: MediaOp::Play });
            check("sound of another app is noticed", r.as_ref().is_ok_and(|o| o.detail.contains("already")), show(&r));
            let _ = tune.wait();
            std::thread::sleep(Duration::from_secs(1));
            let (x, y) = b.rect.center();
            let _ = act(Action::Click { x, y, button: MouseButton::Left, count: 1 });
            let title = || d.context().windows.into_iter().find(|v| v.hwnd == w.hwnd).map_or(String::new(), |w| w.title);
            check("a page plays", wait(10, || title().contains("It plays")), title());
            std::thread::sleep(Duration::from_secs(2));
            for (op, want) in [(MediaOp::Pause, "It rests"), (MediaOp::Play, "It plays"), (MediaOp::Pause, "It rests")] {
                let r = act(Action::Media { op });
                check(&format!("media: {op:?}"), r.is_ok() && wait(3, || title().contains(want)), format!("{}, {}", show(&r), title()));
                std::thread::sleep(Duration::from_secs(1));
            }
        } else { check("find the button for sound", false, String::new()); }
        let r = act(Action::Volume { op: VolumeOp::Set(30) });
        println!("live: volume: {}", show(&r));
        let r = act(Action::PreviousWindow);
        check("the window before", front().is_some_and(|w| w.app == "textedit"), show(&r));
        let r = d.photo(100, &gate.permit());
        // GitHub's Mac has none.
        check("without a camera it says so", r.as_ref().is_err_and(|e| e.to_string().contains("no camera is connected")), r.as_ref().err().map_or(String::new(), |e| format!("{e:#}")));
        failed.load(SeqCst)
    }
}
