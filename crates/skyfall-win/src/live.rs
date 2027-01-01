//! Tests against real apps on the real desktop. They only touch windows they opened themselves.
//! Run with: cargo test -p skyfall-win live -- --ignored --test-threads=1
use super::*;
use std::{path::PathBuf, process::{Child, Command}};
use ::windows::{Win32::UI::WindowsAndMessaging::*, core::w};

const S: Duration = Duration::from_secs(1);

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("skyfall-live-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A window this test opened; closed on every exit path.
struct Mine(i64, Option<Child>);
impl Drop for Mine {
    fn drop(&mut self) {
        // Notepad brings unclosed tabs back in the user's next session, so close ours even after a failure.
        let (h, p) = (win::hwnd(self.0), Gate::new().permit());
        if win::owner(h).1.as_deref() == Some("notepad") && win::title(h).trim_start_matches('*').starts_with("skyfall-") && win::focus(h, &p).unwrap_or(false) {
            for k in ["s", "w"] { let _ = input::hotkey(&["ctrl".into(), k.into()], &p); std::thread::sleep(S / 2); }
        }
        let _ = win::operate(WindowOp::Close, Some(self.0), &Gate::new().permit());
        if let Some(c) = &mut self.1 { let _ = c.kill(); }
    }
}

fn wait_new(before: &[WindowInfo], ok: impl Fn(&WindowInfo) -> bool) -> WindowInfo {
    let find = || win::list().into_iter().find(|w| ok(w) && !before.iter().any(|b| b.hwnd == w.hwnd));
    assert!(poll(15 * S, || find().is_some()), "the test window did not open: {:#?}", win::list());
    find().unwrap()
}

/// Notepad keeps tabs and sessions, so refuse to run next to one the user has open.
fn notepad(file: &std::path::Path) -> Mine {
    let before = win::list();
    assert!(!before.iter().any(|w| w.app == "notepad"), "close Notepad first");
    let child = Command::new("notepad.exe").arg(file).spawn().unwrap();
    let name = file.file_stem().unwrap().to_string_lossy().into_owned();
    Mine(wait_new(&before, |w| w.app == "notepad" && w.title.contains(&name)).hwnd, Some(child))
}

fn keys(k: &str) -> Action { Action::Hotkey { keys: k.split('+').map(str::to_owned).collect() } }

struct Rig { d: Arc<WinDesktop>, gate: Arc<Gate> }
impl Rig {
    fn new() -> Self { Self { d: WinDesktop::new().unwrap(), gate: Gate::new() } }
    fn run(&self, a: Action) -> Outcome {
        assert!(self.d.since_user_input().is_none(), "stopped: the person is back at the computer");
        let t = Instant::now();
        let o = self.d.execute(&a, &self.gate.permit()).unwrap_or_else(|e| panic!("{a:?}: {e:#}"));
        println!("{:>6} ms  verified={}  {}", t.elapsed().as_millis(), o.verified, o.detail);
        o
    }
    fn sure(&self, a: Action) { assert!(self.run(a.clone()).verified, "{a:?} was not verified"); }
    fn focus(&self, h: i64) { self.sure(Action::FocusWindow { hwnd: h, title: "test window".into() }); }
    fn find(&self, h: i64, what: &str, ok: impl Fn(&UiElement) -> bool) -> UiElement {
        let end = Instant::now() + 6 * S;
        loop {
            let all = self.d.inspect(h).unwrap();
            if let Some(e) = all.iter().find(|e| ok(e)) { return e.clone(); }
            assert!(Instant::now() < end, "no {what} in {all:#?}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

#[test]
#[ignore = "scrolls in Edge"]
fn a_scrolled_page_is_read_anew() {
    let r = Rig::new();
    let dir = scratch("scroll");
    let e = edge(&dir, PAGE);
    r.focus(e.0);
    r.find(e.0, "page", |x| x.name == "Press me");
    let (x, y) = win::list().iter().find(|w| w.hwnd == e.0).unwrap().rect.center();
    let doc = |all: &[(UiElement, Arc<uia::Seen>)]| (all.iter().any(|x| x.0.name == "Press me"), all.iter().any(|x| x.0.name == "Far below"), all.iter().find(|x| x.0.role == "document").and_then(|x| x.0.value.clone()).is_some_and(|v| v.ends_with(skyfall_core::MORE_BELOW)));
    // How long the browser goes on describing the old place, asking it directly.
    for (dy, gap) in [(60, 50), (-60, 50), (60, 1000), (-60, 1000)] {
        r.run(Action::Scroll { x, y, dx: 0, dy });
        let t = Instant::now();
        let mut last = None;
        while t.elapsed() < 6 * S {
            let now = doc(&r.d.uia.inspect(e.0).unwrap());
            if last != Some(now) { println!("dy {dy}, every {gap} ms: after {:?} (top, bottom, more below) = {now:?}", t.elapsed()); last = Some(now); }
            std::thread::sleep(Duration::from_millis(gap));
        }
    }
    let t = Instant::now();
    let at = r.d.uia.place(e.0, Some((x, y))).unwrap();
    println!("a long scroll starts {:?} later, from {at:?}", t.elapsed());
    // The same through the live picture.
    for dy in [60, -60, 60] {
        let since = r.d.changes(0, &[], Duration::ZERO).unwrap().version;
        r.run(Action::Scroll { x, y, dx: 0, dy });
        let t = Instant::now();
        let c = r.d.changes(since, &[], 5 * S).unwrap();
        println!("dy {dy}: live picture told of {} new, {} gone after {:?}", c.added.len(), c.removed.len(), t.elapsed());
        assert!(t.elapsed() < S, "too late");
        // The page may still glide then, so whoever scrolls looks a second time, which must be right.
        std::thread::sleep(Duration::from_millis(250));
        let c = r.d.changes(c.version, &[], Duration::ZERO).unwrap();
        let bottom = c.elements.iter().any(|e| e.name == "Far below");
        assert_eq!(bottom, dy > 0, "described the old place, second look after {:?}", t.elapsed());
    }
}

#[test]
#[ignore = "types into Notepad"]
fn notepad_end_to_end() {
    let r = Rig::new();
    let dir = scratch("notepad");
    let file = dir.join("skyfall-typing.txt");
    std::fs::write(&file, "").unwrap();
    let n = notepad(&file);
    let saved = |want: &str| {
        r.run(keys("ctrl+s"));
        let read = || uia::plain(&std::fs::read_to_string(&file).unwrap_or_default());
        assert!(poll(3 * S, || read() == want), "saved {:?}\nwanted {want:?}", read());
    };

    r.focus(n.0);
    let text = "Hello bookkeeper, aaaa  1122 -- नमस्ते café 😀!\nsecond line\twith a tab. The quick brown fox jumps over the lazy dog.";
    r.sure(Action::TypeText { text: text.into() });
    saved(text);

    r.run(keys("ctrl+a"));
    assert_eq!(uia::plain(&r.d.selected_text().unwrap().unwrap()).trim_end(), text);

    let long = "all work and no play makes jack a dull boy; ".repeat(12);
    r.sure(Action::TypeText { text: long.clone() });
    saved(&long);

    let doc = r.find(n.0, "document", |e| e.role == "document" || e.role == "edit");
    println!("{doc:?}");
    r.sure(Action::SetElementText { hwnd: n.0, element: doc.id, text: "drag over this line\nand this".into() });
    saved("drag over this line\nand this");

    let (x, y) = (doc.rect.x + 14, doc.rect.y + 22);
    r.sure(Action::MoveCursor { x: x + 60, y });
    r.run(Action::Drag { from: (x, y), to: (x + 120, y) });
    let sel = r.d.selected_text().unwrap();
    println!("drag selected {sel:?}");
    assert!(sel.is_some_and(|s| "drag over this line".contains(s.trim()) && s.len() > 3));
    r.run(Action::Click { x: x + 60, y, button: MouseButton::Left, count: 2 });
    let word = r.d.selected_text().unwrap().unwrap_or_default();
    println!("double click selected {word:?}");
    assert!(!word.is_empty() && !word.trim().contains(' '));
    drop(n);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "moves windows"]
fn windows_and_screenshots() {
    let r = Rig::new();
    let dir = scratch("windows");
    let file = dir.join("skyfall-window.txt");
    std::fs::write(&file, "screenshot me").unwrap();
    let n = notepad(&file);
    let op = |op| r.sure(Action::Window { op, hwnd: Some(n.0) });
    r.focus(n.0);
    for o in [WindowOp::Maximize, WindowOp::SnapLeft, WindowOp::SnapLeft, WindowOp::SnapRight, WindowOp::Minimize, WindowOp::SnapLeft, WindowOp::Minimize, WindowOp::Restore] { op(o); }
    println!("{:?}", r.d.context().windows);

    let out = std::env::var("SKYFALL_SHOTS").map(PathBuf::from).ok();
    let shot = |name: &str, t, max, ex: &[String]| {
        let t0 = Instant::now();
        let s = r.d.screenshot(t, max, ex).unwrap();
        println!("{name}: {}x{} origin {:?} scale {} {} KB {:?}", s.width, s.height, s.origin, s.scale, s.jpeg.len() / 1024, t0.elapsed());
        if let Some(d) = &out { std::fs::write(d.join(format!("{name}.jpg")), &s.jpeg).unwrap(); }
        let img = image::load_from_memory(&s.jpeg).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (s.width, s.height));
        (s, img)
    };
    r.focus(n.0);
    std::thread::sleep(Duration::from_millis(400));
    let frame = win::frame(win::hwnd(n.0));
    let (s, img) = shot("window", ShotTarget::Window { hwnd: n.0 }, 1000, &[]);
    assert_eq!(s.origin, (frame.x, frame.y));
    assert!((s.height as f32 * s.scale - frame.h as f32).abs() <= 2.0);
    assert!(img.pixels().any(|p| p.0[0] > 200) || img.pixels().any(|p| p.0[0] < 60));
    assert!(img.pixels().map(|p| p.0).collect::<std::collections::HashSet<_>>().len() > 20, "blank capture");

    let private = ["notepad".to_string()];
    let (s, img) = shot("monitor-private", ShotTarget::Monitor { index: 0 }, 1568, &private);
    for (x, y, p) in img.enumerate_pixels() {
        let at = (s.origin.0 + (x as f32 * s.scale) as i32, s.origin.1 + (y as f32 * s.scale) as i32);
        let inner = Rect { x: frame.x + 12, y: frame.y + 12, w: frame.w - 24, h: frame.h - 24 };
        if inner.contains(at.0, at.1) { assert!(p.0.iter().all(|c| *c < 12), "private pixel at {at:?}: {p:?}"); }
    }
    let (_, img) = shot("window-private", ShotTarget::Window { hwnd: n.0 }, 600, &private);
    assert!(img.pixels().all(|p| p.0.iter().all(|c| *c < 12)));
    println!("{:?}", r.d.monitors());
    drop(n);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "opens Calculator"]
fn calculator_by_elements_and_previous_window() {
    let r = Rig::new();
    let t = Instant::now();
    let apps = r.d.apps();
    println!("{} apps in {:?}", apps.len(), t.elapsed());
    for a in apps.iter() { println!("  {} | {} | {:?}", a.name, a.id, a.aliases); }
    let app = apps.iter().find(|a| a.name == "Calculator").expect("Calculator is installed");
    let before = win::list();
    assert!(!before.iter().any(|w| w.title == "Calculator"), "close Calculator first");
    r.sure(Action::LaunchApp { app_id: app.id.clone(), name: app.name.clone() });
    let c = Mine(wait_new(&before, |w| w.title == "Calculator").hwnd, None);
    println!("{:?}", win::list().iter().find(|w| w.hwnd == c.0));
    r.find(c.0, "Five", |e| e.name == "Five");
    for name in ["Five", "Plus", "Three", "Equals"] {
        let e = r.find(c.0, name, |e| e.name == name && e.role == "button");
        r.run(Action::InvokeElement { hwnd: c.0, element: e.id });
    }
    r.find(c.0, "result 8", |e| e.name == "Display is 8");
    let seven = r.find(c.0, "Seven", |e| e.name == "Seven");
    let (x, y) = seven.rect.center();
    assert_eq!(r.d.element_at(x, y).unwrap().unwrap().name, "Seven");
    r.run(Action::Click { x, y, button: MouseButton::Left, count: 1 });
    r.find(c.0, "result 7", |e| e.name == "Display is 7");
    assert!(r.d.execute(&Action::InvokeElement { hwnd: c.0, element: 9999 }, &r.gate.permit()).is_err());
    assert!(r.d.execute(&Action::LaunchApp { app_id: "cmd.exe".into(), name: "x".into() }, &r.gate.permit()).is_err());

    let dir = scratch("previous");
    let file = dir.join("skyfall-previous.txt");
    std::fs::write(&file, "x").unwrap();
    let n = notepad(&file);
    r.focus(c.0);
    r.focus(n.0);
    r.sure(Action::PreviousWindow);
    assert_eq!(win::foreground(), win::hwnd(c.0));
    r.sure(Action::PreviousWindow);
    assert_eq!(win::foreground(), win::hwnd(n.0));
    drop(n);
    r.sure(Action::Window { op: WindowOp::Close, hwnd: Some(c.0) });
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "opens Notepad and Calculator through Start"]
fn apps_open_through_start() {
    let r = Rig::new();
    let apps = r.d.apps();
    for name in ["Notepad", "Calculator"] {
        let app = apps.iter().find(|a| a.name == name).expect("installed");
        let mut seen = 0;
        for _ in 0..5 {
            let before = win::list();
            assert!(!before.iter().any(|w| apps::is_window_of(app, w)), "close {name} first");
            let o = r.run(Action::LaunchApp { app_id: app.id.clone(), name: app.name.clone() });
            let new = Mine(wait_new(&before, |w| apps::is_window_of(app, w)).hwnd, None);
            assert!(name != "Notepad" || !old_note(&win::title(win::hwnd(new.0))), "an old file is in front");
            std::thread::sleep(S / 2);
            drop(new);
            assert!(o.verified, "{o:?}");
            seen += u32::from(o.detail.ends_with("from Start"));
            assert!(poll(5 * S, || !win::list().iter().any(|w| apps::is_window_of(app, w))), "{name} did not close");
            std::thread::sleep(S);
        }
        println!("{name}: {seen} of 5 through Start");
        // A busy PC may miss the time limit once and open directly.
        assert!(seen >= 4);
    }
}

const PAGE: &str = r#"<!doctype html><title>skyfall test page</title><body style="font:20px sans-serif">
<h1>Heading</h1><p>Paragraph text</p><label>Name <input id=n></label><label>Secret <input type=password value=hunter2></label>
<label><input type=checkbox>Agree</label><button onclick="this.textContent='Clicked'">Press me</button>
<div contenteditable role=textbox aria-label=Message oninput="heard.textContent='heard '+this.innerText.length" style="border:1px solid;min-height:40px">old</div><p id=heard></p>
<div role=button aria-label="Fancy" onclick="document.title='fancy done'"><span>icon</span></div>
<select aria-label=Size><option>Small<option>Large</select><textarea aria-label=Area style="width:90%;height:120px"></textarea><div style="height:4000px"></div><p>Far below</p>"#;

/// Ten seconds of barely audible noise.
fn wav() -> Vec<u8> {
    let n = 80_000u32;
    let mut v = b"RIFF".to_vec();
    v.extend((36 + n).to_le_bytes());
    v.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    v.extend(8000u32.to_le_bytes());
    v.extend(8000u32.to_le_bytes());
    v.extend([1, 0, 8, 0]);
    v.extend(b"data");
    v.extend(n.to_le_bytes());
    v.extend((0..n).map(|i| 128 + (i / 40 % 2) as u8));
    v
}

/// Tells whether Word and Excel could take more than one character at a time. Only the present pace has to be right; the rest is printed.
#[test]
#[ignore = "types into Word and Excel"]
fn typing_pace_in_office() {
    let r = Rig::new();
    let dir = scratch("office");
    for (app, name) in [("winword", "skyfall-typing.docx"), ("excel", "skyfall-typing.csv")] {
        let file = dir.join(name);
        std::fs::write(&file, office::build(name, "").unwrap_or_default()).unwrap();
        let before = win::list();
        Command::new("cmd").args(["/C", "start", ""]).arg(&file).status().unwrap();
        let w = Mine(wait_new(&before, |w| w.app == app && w.title.contains("skyfall-typing")).hwnd, None);
        // Office draws its window long before it takes keys.
        std::thread::sleep(5 * S);
        r.focus(w.0);
        for batch in [1, 2, 4, 8, 24] {
            // Numbered words show which one was lost or came twice.
            let text = format!("Pace {batch}{}", (100..250).map(|n| format!(" w{n}")).collect::<String>());
            if app == "winword" { r.run(keys("ctrl+a")); }
            assert!(r.d.since_user_input().is_none(), "stopped: the person is back at the computer");
            let (p, t) = (r.gate.permit(), Instant::now());
            input::type_keys(win::hwnd(w.0), &text, batch, p.takeovers(), &p).unwrap();
            let took = t.elapsed();
            if app == "excel" { r.run(keys("enter")); r.run(keys("ctrl+s")); }
            let read = || if app == "excel" { std::fs::read_to_string(&file).unwrap_or_default() } else { r.d.uia.focused_text().unwrap_or_default() };
            let right = poll(5 * S, || read().lines().any(|l| l.trim_end() == text));
            println!("{app}, {batch} at once: {} characters in {took:?}, right: {right}", text.len());
            assert!(right || batch > 1, "{:?}", read());
        }
        // Saved, so that closing asks nothing.
        r.run(keys("ctrl+s"));
        std::thread::sleep(2 * S);
        drop(w);
    }
    poll(5 * S, || std::fs::remove_dir_all(&dir).is_ok());
}

fn edge_exe() -> PathBuf {
    ["C:\\Program Files (x86)", "C:\\Program Files"].map(|p| PathBuf::from(p).join("Microsoft\\Edge\\Application\\msedge.exe")).into_iter().find(|p| p.exists()).unwrap()
}

fn edge(dir: &std::path::Path, page: &str) -> Mine {
    std::fs::write(dir.join("page.html"), page).unwrap();
    let before = win::list();
    let child = Command::new(edge_exe()).args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--autoplay-policy=no-user-gesture-required", "--mute-audio"])
        .arg(format!("--user-data-dir={}", dir.join("profile").display()))
        .arg(format!("--app=file:///{}", dir.join("page.html").display()).replace('\\', "/")).spawn().unwrap();
    Mine(wait_new(&before, |w| w.app == "msedge" && w.title.contains("skyfall test page")).hwnd, Some(child))
}

#[test]
#[ignore = "opens Edge with a throw-away profile"]
fn browser_page() {
    let r = Rig::new();
    let dir = scratch("edge");
    let e = edge(&dir, PAGE);
    r.focus(e.0);
    let t = Instant::now();
    let all = r.d.inspect(e.0).unwrap();
    println!("first inspect {:?}", t.elapsed());
    assert!(all.iter().any(|x| x.name == "Press me"), "the page is missing: {all:#?}");
    for x in &all { println!("{}{} {:?} = {:?} pw={}", "  ".repeat(x.depth as usize), x.role, x.name, x.value, x.is_password); }

    let name = r.find(e.0, "Name field", |x| x.role == "edit" && x.name.starts_with("Name"));
    r.sure(Action::SetElementText { hwnd: e.0, element: name.id, text: "Zoë ünï".into() });
    let secret = r.find(e.0, "password field", |x| x.is_password);
    assert!(secret.value.is_none(), "{secret:?}");
    let agree = r.find(e.0, "checkbox", |x| x.role == "checkbox");
    assert_eq!(agree.value.as_deref(), Some("off"));
    r.sure(Action::InvokeElement { hwnd: e.0, element: agree.id });
    let button = r.find(e.0, "button", |x| x.name == "Press me");
    r.run(Action::InvokeElement { hwnd: e.0, element: button.id });
    r.find(e.0, "changed button", |x| x.name == "Clicked");
    // The ids are from the inspection above now, so go through a stale one on purpose.
    let again = r.find(e.0, "button", |x| x.name == "Clicked");
    assert!(r.d.execute(&Action::InvokeElement { hwnd: e.0, element: again.id }, &r.gate.permit()).is_ok());
    let msg = r.find(e.0, "message box", |x| x.name == "Message");
    r.sure(Action::SetElementText { hwnd: e.0, element: msg.id, text: "typed into\na rich box".into() });
    // Mail and chat pages save and send what they were told of, not what stands there.
    r.find(e.0, "the page was told", |x| x.name == "heard 21");
    let size = r.find(e.0, "drop-down list", |x| x.name == "Size");
    let t = Instant::now();
    r.sure(Action::SetElementText { hwnd: e.0, element: size.id, text: "Large".into() });
    println!("chose from a list in {:?}", t.elapsed());
    let fancy = r.find(e.0, "fancy", |x| x.name == "Fancy");
    let (x, y) = fancy.rect.center();
    let hit = r.d.element_at(x, y).unwrap().unwrap();
    assert_eq!((hit.role.as_str(), hit.name.as_str()), ("button", "Fancy"));

    // Real key events, into a field that is not a classic edit control.
    let area = r.find(e.0, "text area", |x| x.name == "Area");
    let (ax, ay) = area.rect.center();
    r.run(Action::Click { x: ax, y: ay, button: MouseButton::Left, count: 1 });
    let text = "Hello bookkeeper, aaaa  1122 -- नमस्ते दोस्तो café 😀!\nThe Quick BROWN fox. ".repeat(3);
    r.sure(Action::TypeText { text: text.clone() });
    let read = || uia::plain(&r.find(e.0, "text area", |x| x.name == "Area").value.unwrap_or_default());
    assert_eq!(read(), text);
    // Cancelling stops typing part-way.
    r.run(keys("ctrl+a"));
    let (d, p) = (r.d.clone(), r.gate.permit());
    let t = std::thread::spawn(move || d.execute(&Action::TypeText { text: "x".repeat(60_000) }, &p));
    std::thread::sleep(Duration::from_millis(300));
    let t0 = Instant::now();
    r.gate.cancel_all();
    r.d.release_inputs();
    assert!(t.join().unwrap().unwrap_err().is::<Halt>());
    println!("cancel took {:?}, after {} characters", t0.elapsed(), read().len());
    assert!(!read().is_empty());

    assert!(!all.iter().any(|x| x.name == "Far below"));
    // The page is still busy with the text, so it takes the notches as one.
    r.sure(Action::Scroll { x, y: y + 60, dx: 0, dy: 60 });
    r.find(e.0, "bottom of the page", |x| x.name == "Far below");

    r.sure(Action::Window { op: WindowOp::Close, hwnd: Some(e.0) });
    drop(e);
    poll(5 * S, || std::fs::remove_dir_all(&dir).is_ok());
}

#[test]
#[ignore = "plays sound (muted) in Edge with a throw-away profile"]
fn media_keys() {
    let r = Rig::new();
    let dir = scratch("media");
    std::fs::write(dir.join("tone.wav"), wav()).unwrap();
    let e = edge(&dir, &format!("{PAGE}<audio loop autoplay src=tone.wav></audio>"));
    let ours = || r.d.context().windows.iter().any(|w| w.hwnd == e.0);
    assert!(ours());
    let session = || windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|m| m.join()).and_then(|m| m.GetCurrentSession())
        .and_then(|s| s.SourceAppUserModelId()).map(|s| s.to_string()).unwrap_or_default();
    poll(5 * S, || !session().is_empty());
    println!("media session: {:?}", session());
    if session().to_lowercase().contains("edge") {
        r.sure(Action::Media { op: MediaOp::Pause });
        r.sure(Action::Media { op: MediaOp::Play });
        r.sure(Action::Media { op: MediaOp::PlayPause });
    } else { println!("SKIPPED media: the current session is not ours"); }
    drop(e);
    poll(5 * S, || std::fs::remove_dir_all(&dir).is_ok());
}

/// The user's own browser is off limits here, so this checks how a link is recognised without sending one to it.
#[test]
#[ignore = "opens Edge with a throw-away profile"]
fn a_new_tab_is_recognised() {
    use std::io::{Read, Write};
    let d = WinDesktop::new().unwrap();
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let site = format!("http://{}", server.local_addr().unwrap());
    let page = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<title>skyfall tab - {}</title><input value=trap.example.com>", host(&site));
    std::thread::spawn(move || for mut c in server.incoming().flatten() {
        let _ = c.read(&mut [0; 4096]);
        let _ = c.write_all(page.as_bytes());
    });
    let dir = scratch("tab");
    let open = |url: &str| Command::new(edge_exe()).args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--mute-audio"])
        .arg(format!("--user-data-dir={}", dir.join("profile").display())).arg(url).spawn().unwrap();
    let before = win::list();
    let child = open(&format!("{site}/one"));
    let e = Mine(wait_new(&before, |w| w.app == "msedge" && w.title.contains("skyfall tab")).hwnd, Some(child));
    let first = d.uia.browser(e.0).unwrap();
    println!("{first:?}");
    assert_eq!((arrived(None, &first, true, &site, Duration::ZERO), arrived(Some(&first), &first, false, &site, 9 * S)), (Some("new_window"), None));
    let mut ms: Vec<u128> = (0..20).map(|_| { let t = Instant::now(); d.uia.browser(e.0).unwrap(); t.elapsed().as_millis() }).collect();
    ms.sort_unstable();
    println!("reading the address bar: n=20 P50 {} P95 {} ms", ms[9], ms[18]);
    let t = Instant::now();
    let mut second = open(&format!("{site}/two"));
    assert!(poll(8 * S, || arrived(Some(&first), &d.uia.browser(e.0).unwrap_or_default(), false, &site, Duration::ZERO) == Some("new_tab")), "{:?}", d.uia.browser(e.0));
    println!("new tab recognised after {:?}", t.elapsed());
    let _ = second.wait();

    let (p, tabs) = (Gate::new().permit(), || d.uia.browser(e.0).unwrap_or_default().tabs);
    assert!(win::focus(win::hwnd(e.0), &p).unwrap());
    assert!(d.existing_tab(&site, "msedge", &p).unwrap().is_none(), "the site is in front already");
    // Another site in front.
    let mut third = open("about:blank");
    assert!(poll(8 * S, || tabs() == 3 && d.uia.browser(e.0).unwrap().address.is_some_and(|a| host(&a) != host(&site))));
    let _ = third.wait();
    let t = Instant::now();
    let (ok, data) = d.existing_tab(&site, "msedge", &p).unwrap().expect("the tab was not found");
    println!("went to the open tab in {:?}", t.elapsed());
    assert!(ok && data["opened_in"] == "existing_tab" && data["hwnd"] == e.0 && tabs() == 3);
    let t = Instant::now();
    let (ok, data) = d.new_tab(&format!("{site}/three"), None, &p).unwrap().expect("no new tab");
    println!("typed into a new tab in {:?}", t.elapsed());
    assert!(ok && data["opened_in"] == "new_tab" && data["hwnd"] == e.0 && tabs() == 4);
    assert!(d.uia.browser(e.0).unwrap().address.is_some_and(|a| a.ends_with("/three")));
    drop(e);
    poll(5 * S, || std::fs::remove_dir_all(&dir).is_ok());
}

#[test]
#[ignore = "moves the pointer"]
fn takeover_is_noticed_quickly_and_our_own_input_is_not() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput};
    let d = WinDesktop::new().unwrap();
    let (tx, rx) = channel();
    d.on_user_input(move |t| { let _ = tx.send((t, Instant::now())); });
    let p = Gate::new().permit();
    for i in 0..40 { input::move_to(300 + i * 5, 300, &p).unwrap(); }
    input::hotkey(&["f24".into()], &p).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    assert!(rx.try_recv().is_err() && d.since_user_input().is_none(), "our own input counted");
    // Without our tag it looks like a touchpad, which has no device either.
    let shove = |dx| {
        let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dwFlags: MOUSEEVENTF_MOVE, ..Default::default() } } };
        unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
    };
    shove(10);
    std::thread::sleep(Duration::from_millis(250));
    assert!(rx.try_recv().is_err(), "a knock counted");
    let mut us: Vec<u128> = (0..40).map(|i| {
        let t = Instant::now();
        shove(if i % 2 == 0 { 60 } else { -60 });
        let (_, at) = rx.recv_timeout(S).expect("takeover was missed");
        std::thread::sleep(Duration::from_millis(230));
        (at - t).as_micros()
    }).collect();
    us.sort_unstable();
    println!("takeover noticed: n=40 P50 {} P95 {} max {} us", us[19], us[37], us[39]);
    assert!(us[37] < 20_000);
}

#[test]
#[ignore = "opens an Explorer window, uses the Recycle Bin"]
fn files_explorer_and_search() {
    let r = Rig::new();
    let dir = scratch("files");
    let before = win::list();
    r.sure(Action::OpenPath { path: dir.display().to_string() });
    let name = dir.file_name().unwrap().to_string_lossy().into_owned();
    let w = Mine(wait_new(&before, |w| w.title.contains(&name)).hwnd, None);
    println!("{:?}", win::list().iter().find(|x| x.hwnd == w.0));
    drop(w);
    let f = dir.join("recycle me skyfall.txt");
    std::fs::write(&f, "x").unwrap();
    r.sure(Action::DeletePath { path: f.display().to_string(), permanent: false });
    std::fs::remove_dir_all(dir).unwrap();

    for q in ["documents", "skyfall", "pdf", "zzqqxxnothing"] {
        let o = r.run(Action::SearchFiles { query: q.into() });
        println!("   {} hits, fields {:?}", o.data.as_array().unwrap().len(), o.data[0].as_object().map(|m| m.keys().cloned().collect::<Vec<_>>()));
    }
}

#[test]
#[ignore = "changes the volume and puts it back"]
fn volume_round_trip() {
    let r = Rig::new();
    let (level, muted) = audio::read().unwrap();
    let ops = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        for op in [VolumeOp::Mute, VolumeOp::Down(5), VolumeOp::Set(20), VolumeOp::Up(5), VolumeOp::ToggleMute, VolumeOp::Unmute] { r.sure(Action::Volume { op }); }
        assert_eq!(audio::read().unwrap(), (25, false));
    }));
    r.sure(Action::Volume { op: VolumeOp::Set(level) });
    if muted { r.sure(Action::Volume { op: VolumeOp::Mute }); }
    assert_eq!(audio::read().unwrap(), (level, muted));
    ops.unwrap();
}

#[test]
#[ignore = "presses shortcuts in a Notepad window"]
fn stop_shortcut_fires_and_reports_conflicts() {
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    let r = Rig::new();
    let dir = scratch("hotkey");
    let file = dir.join("skyfall-hotkey.txt");
    std::fs::write(&file, "").unwrap();
    let n = notepad(&file);
    r.focus(n.0);
    let hits = Arc::new(AtomicU32::new(0));
    let count = |by: u32| { let h = hits.clone(); move || { h.fetch_add(by, SeqCst); if by == 100 { panic!("callback panic") } } };
    let press = |k: &str| { let t = Instant::now(); let was = hits.load(SeqCst); r.run(keys(k)); let ok = poll(S / 2, || hits.load(SeqCst) != was); println!("{k}: {ok} {:?}", t.elapsed()); ok };

    let a = hotkeys::spawn_stop_thread("Ctrl+Alt+F22", count(1)).unwrap();
    assert!(hotkeys::spawn_stop_thread("Ctrl+Alt+F22", || ()).is_err());
    let b = hotkeys::spawn_stop_thread("Ctrl+Alt+F23", count(100)).unwrap();
    assert!(press("ctrl+alt+f22") && press("ctrl+alt+f23") && press("ctrl+alt+f23"));
    assert_eq!(hits.load(SeqCst), 201);
    assert!(a.set_shortcut("Ctrl+Alt+F23").is_err() && a.set_shortcut("nonsense").is_err());
    assert!(press("ctrl+alt+f22"), "a failed change must keep the old shortcut");
    a.set_shortcut("Ctrl+Alt+F21").unwrap();
    assert!(!press("ctrl+alt+f22") && press("ctrl+alt+f21"));
    drop(b);
    a.set_shortcut("Ctrl+Alt+F23").unwrap();
    drop(a);
    drop(hotkeys::spawn_stop_thread("Ctrl+Alt+F23", || ()).unwrap());
    // Our own input must not look like the person taking over.
    println!("since user input: {:?}", r.d.since_user_input());
    drop(n);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "opens Notepad"]
fn the_model_follows_the_front_window() {
    let r = Rig::new();
    let dir = scratch("model");
    let file = dir.join("skyfall-model.txt");
    std::fs::write(&file, "").unwrap();
    let n = notepad(&file);
    r.focus(n.0);
    let all = r.d.changes(0, &[], Duration::ZERO).unwrap();
    assert!(all.front == Some(n.0) && all.fresh && all.windows.iter().any(|w| w.hwnd == n.0) && all.added.len() == all.elements.len());
    let doc = all.elements.iter().find(|e| e.role == "document" || e.role == "edit").expect("the text field").clone();
    let t = Instant::now();
    assert!(r.d.inspect(n.0).unwrap().iter().any(|e| e.id == doc.id && e.name == doc.name), "ids must stay the same");
    println!("{} elements, read again in {:?}", all.elements.len(), t.elapsed());
    let v = r.d.changes(0, &[], Duration::ZERO).unwrap().version;
    r.sure(Action::TypeText { text: "seen".into() });
    let t = Instant::now();
    let mut c = r.d.changes(v, &[], 2 * S).unwrap();
    while !c.changed.iter().any(|e| e.id == doc.id && e.value.as_deref().is_some_and(|v| v.contains("seen"))) && t.elapsed() < 3 * S { c = r.d.changes(c.version, &[], S).unwrap(); }
    println!("typing reported after {:?}: {} changed, {} added, {} removed", t.elapsed(), c.changed.len(), c.added.len(), c.removed.len());
    assert!(c.changed.iter().any(|e| e.id == doc.id) && !c.fresh);
    let hidden = r.d.changes(0, &["notepad".into()], Duration::ZERO).unwrap();
    assert!(hidden.front.is_none() && hidden.elements.is_empty() && !hidden.windows.iter().any(|w| w.hwnd == n.0));
    // Back in the open, an id given before still works.
    assert!(r.d.inspect(n.0).unwrap().iter().any(|e| e.id == doc.id));
    r.sure(Action::SetElementText { hwnd: n.0, element: doc.id, text: "by its old id".into() });
    r.run(keys("ctrl+s"));
    drop(n);
    let _ = std::fs::remove_dir_all(dir);
}

/// A plain window of our own above all others, which leaves the keyboard where it is.
struct Cover(i64);
impl Cover {
    /// Over the whole main screen.
    fn new() -> Self { Self::at(shot::monitors().into_iter().find(|m| m.primary).unwrap().rect) }
    fn at(m: Rect) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let h = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE, w!("STATIC"), w!("skyfall test cover"), WS_POPUP, m.x, m.y, m.w, m.h, None, None, None, None).unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            tx.send(win::id(h)).unwrap();
            let mut msg = MSG::default();
            while IsWindow(Some(h)).as_bool() && GetMessageW(&mut msg, None, 0, 0).0 > 0 { DispatchMessageW(&msg); }
        });
        Self(rx.recv().unwrap())
    }
}
impl Drop for Cover {
    fn drop(&mut self) { let _ = unsafe { PostMessageW(Some(win::hwnd(self.0)), WM_CLOSE, Default::default(), Default::default()) }; }
}

#[test]
#[ignore = "only a part of the next one"]
fn nudge_from_another_process() { input::nudge(); }

fn drawn(h: i64) -> bool { win::children(win::hwnd(h)).into_iter().any(|c| win::class(c) == "Chrome_RenderWidgetHostHWND") }

/// Edge with this page, opened behind another window and not drawn yet. None if it was quicker than that, which happens now and then.
fn edge_behind(dir: &std::path::Path, page: &str) -> Option<(Mine, Cover)> {
    let cover = Cover::new();
    // For a while after an input, Windows lets no app but the one that got or sent it open in front.
    assert!(Command::new(std::env::current_exe().unwrap()).args(["--ignored", "live::nudge_from_another_process"]).stdout(std::process::Stdio::null()).status().unwrap().success());
    let e = edge(dir, page);
    std::thread::sleep(S);
    println!("covered: page drawn {}, Edge in front {}", drawn(e.0), win::foreground() == win::hwnd(e.0));
    if drawn(e.0) { return None; }
    let _ = unsafe { SetWindowPos(win::hwnd(cover.0), Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    Some((e, cover))
}

/// As if somebody other than Skyjet did it.
fn bring_forward(h: i64) {
    input::nudge();
    let _ = unsafe { SetForegroundWindow(win::hwnd(h)) };
    assert!(poll(S, || win::foreground() == win::hwnd(h)), "the window did not come to the front");
}

#[test]
#[ignore = "opens Edge behind a window of its own"]
fn a_page_opened_behind_others_appears() {
    let r = Rig::new();
    let mut shown = [0, 0];
    for by_focus in [true, false, true, false, true, false] {
        let dir = scratch("behind");
        let Some((e, _cover)) = edge_behind(&dir, PAGE) else { continue };
        let (h, drawn) = (win::hwnd(e.0), || drawn(e.0));
        let t = Instant::now();
        if by_focus {
            r.focus(e.0);
            assert!(poll(2 * S, drawn), "focusing left the page blank");
            println!("drawn {:?} after focusing", t.elapsed());
        } else {
            bring_forward(e.0);
            std::thread::sleep(S);
            println!("in front {}, page drawn without help {}", win::foreground() == h, drawn());
        }
        let t = Instant::now();
        let all = r.d.inspect(e.0).unwrap();
        println!("read in {:?}", t.elapsed());
        assert!(all.iter().any(|x| x.name == "Press me"), "the page is missing: {all:#?}");
        shown[by_focus as usize] += 1;
        drop(e);
        poll(5 * S, || std::fs::remove_dir_all(&dir).is_ok());
    }
    assert!(shown.iter().all(|n| *n > 0), "Edge did not open behind often enough: {shown:?}");
}

#[test]
#[ignore = "shows two windows of its own"]
fn a_scroll_goes_beside_a_popup_over_the_middle() {
    let front = Cover::at(Rect { x: 100, y: 100, w: 800, h: 600 });
    bring_forward(front.0);
    let (f, r) = (win::hwnd(front.0), win::frame(win::hwnd(front.0)));
    let (x, y) = r.center();
    assert_eq!(input::beside_popup(x, y), (x, y), "nothing is in the way");
    let popup = Cover::at(Rect { x: x - 300, y: y - 150, w: 600, h: 300 });
    assert!(poll(S, || input::window_at(x, y) == win::hwnd(popup.0)), "the pop-up is not over the middle");
    let (bx, by) = input::beside_popup(x, y);
    println!("({x}, {y}) became ({bx}, {by}) in {r:?}");
    assert!(input::window_at(bx, by) == f, "still not on the window in front");
    assert_eq!(input::beside_popup(x + 50, y), (x + 50, y), "a spot in the pop-up that was chosen on purpose stays");
    drop(popup);
    assert!(poll(S, || input::beside_popup(x, y) == (x, y)), "the middle is free again");
}

/// Windows once ended Skyjet over an event of a window that was no longer followed. Touches nothing on the screen.
#[test]
#[ignore = "watches the windows that are open for 50 seconds"]
fn following_many_windows_quickly_is_survived() {
    let heard = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let all: Vec<_> = (0..3).map(|n| { let heard = heard.clone(); std::thread::spawn(move || {
        let (u, begun, mut turns) = (crate::uia::Uia::new(Default::default()), Instant::now(), n);
        while begun.elapsed() < Duration::from_secs(50) {
            let open = win::list();
            let Some(w) = open.get(turns % open.len().max(1)) else { break };
            let heard = heard.clone();
            let _ = u.follow(Some((w.hwnd, Arc::new(move |_| { heard.fetch_add(1, std::sync::atomic::Ordering::SeqCst); }))));
            let _ = u.inspect(w.hwnd);
            std::thread::sleep(Duration::from_millis(turns as u64 * 7 % 40));
            turns += 1;
        }
        let _ = u.follow(None);
        turns
    }) }).collect();
    let turns: usize = all.into_iter().map(|t| t.join().unwrap()).sum();
    println!("{turns} windows followed, {} events", heard.load(std::sync::atomic::Ordering::SeqCst));
}

/// The tabs that addresses leave behind in the browser in front, which is to be one just opened for this test.
#[test]
#[ignore = "opens pages of real shops in the browser window in front"]
fn real_shops_share_one_tab() {
    let _ = tracing_subscriber::fmt().with_test_writer().try_init();
    let (d, p) = (WinDesktop::new().unwrap(), Gate::new().permit());
    let w = win::list().into_iter().find(|w| w.foreground).unwrap();
    let see = |what: &str| { let b = d.uia.browser(w.hwnd).unwrap_or_default(); println!("{what}: {} tabs, {:?}", b.tabs, b.address); b.tabs };
    assert_eq!(see("start"), 1, "open a new browser window first");
    assert!(w.title.contains("Wikipedia"), "and go to Wikipedia in it: {}", w.title);
    let _closed = Mine(w.hwnd, None);
    for url in ["https://www.amazon.in/s?k=wireless+mouse", "https://www.amazon.in/s?k=wireless+keyboard&s=price-asc-rank", "https://www.amazon.in/s?k=usb+cable"] {
        let t = Instant::now();
        let r = d.open_url(url, &p).unwrap();
        println!("{r:?} in {:?}", t.elapsed());
        std::thread::sleep(2 * S);
        see(url);
    }
    for url in ["https://www.flipkart.com/search?q=mouse", "https://www.youtube.com/results?search_query=lofi"] {
        println!("{:?}", d.go_on_here(url, &p).unwrap());
        std::thread::sleep(2 * S);
    }
    // The page that was there before stays, and everything else shares one tab.
    assert_eq!(see("end"), 2);
}
