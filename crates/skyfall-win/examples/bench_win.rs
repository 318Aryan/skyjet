//! Latency of seeing and acting, against test windows that it opens and closes itself.
//! cargo run --release -p skyfall-win --example bench_win -- quiet   (off-screen windows, takes no focus)
//! cargo run --release -p skyfall-win --example bench_win -- model   (needs one window in front for a minute)
//! cargo run --release -p skyfall-win --example bench_win -- live    (takes mouse and keyboard; stops when you touch them)
use skyfall_core::*;
use skyfall_win::WinDesktop;
use std::{process::{Child, Command}, sync::{Arc, Mutex}, time::{Duration, Instant}};
use windows::Win32::{
    Foundation::{FILETIME, HWND, LPARAM, LRESULT, WPARAM},
    System::{ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX}, Threading::{GetCurrentProcess, GetProcessTimes}},
    UI::{Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
};
use windows::core::{HSTRING, PCWSTR, w};

const MS: Duration = Duration::from_millis(1);

/// Children die with the bench, however it ends.
struct Apps(Vec<Child>);
impl Drop for Apps { fn drop(&mut self) { for c in &mut self.0 { let _ = c.kill(); let _ = c.wait(); } } }

fn bench(name: &str, runs: usize, mut f: impl FnMut(usize)) {
    let mut ms: Vec<f64> = (0..runs).map(|i| { let t = Instant::now(); f(i); t.elapsed().as_secs_f64() * 1000.0 }).collect();
    ms.sort_by(f64::total_cmp);
    let p = |q: f64| ms[((runs as f64 * q).ceil() as usize).clamp(1, runs) - 1];
    println!("{name:<34} n={runs:<4} P50 {:>8.2}  P95 {:>8.2}  max {:>8.2} ms", p(0.50), p(0.95), ms[runs - 1]);
}

fn cpu() -> Duration {
    let mut t = [FILETIME::default(); 4];
    let [a, b, c, d] = &mut t;
    unsafe { GetProcessTimes(GetCurrentProcess(), a, b, c, d) }.unwrap();
    let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) + u64::from(f.dwLowDateTime);
    Duration::from_nanos((ticks(t[2]) + ticks(t[3])) * 100)
}

fn idle_cpu(name: &str) {
    let (t, c) = (Instant::now(), cpu());
    std::thread::sleep(Duration::from_secs(10));
    println!("{name:<34} {:.3} % of one core over 10 s", (cpu() - c).as_secs_f64() / t.elapsed().as_secs_f64() * 100.0);
}

// ---- the test window: `bench_win fixture <title> <on-screen> <ms per typed character>` ----

static SLOW: Mutex<Duration> = Mutex::new(Duration::ZERO);

/// Collects what is typed as its own window text; taking its time over each character if asked to.
unsafe extern "system" fn pad(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_LBUTTONDOWN => { let _ = SetFocus(Some(h)); LRESULT(0) }
            WM_CHAR => {
                std::thread::sleep(*SLOW.lock().unwrap());
                let mut buf = vec![0u16; 8192];
                let n = GetWindowTextW(h, &mut buf) as usize;
                buf[n] = wp.0 as u16;
                let _ = SetWindowTextW(h, PCWSTR(buf.as_ptr()));
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, wp, l),
        }
    }
}

unsafe extern "system" fn frame(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_DESTROY => { PostQuitMessage(0); LRESULT(0) }
            WM_ACTIVATE if wp.0 & 0xFFFF != 0 => { if let Ok(p) = GetDlgItem(Some(h), 900) { let _ = SetFocus(Some(p)); } LRESULT(0) }
            // Renames the first button, to time how fast a change is noticed.
            WM_APP => { if let Ok(b) = GetDlgItem(Some(GetDlgItem(Some(h), 100).unwrap_or(h)), 1) { let _ = SetWindowTextW(b, &HSTRING::from(format!("Changed {}", wp.0))); } LRESULT(0) }
            _ => DefWindowProcW(h, m, wp, l),
        }
    }
}

fn fixture(title: &str, on_screen: bool, slow: u64) -> anyhow::Result<()> {
    skyfall_win::set_dpi_aware();
    *SLOW.lock().unwrap() = Duration::from_millis(slow);
    unsafe {
        for (name, f) in [(w!("BenchFrame"), frame as unsafe extern "system" fn(_, _, _, _) -> _), (w!("BenchPad"), pad)] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(f), lpszClassName: name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        }
        let x = if on_screen { 80 } else { GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 60 };
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("BenchFrame"), &HSTRING::from(title), WS_OVERLAPPEDWINDOW, x, 80, 900, 700, None, None, None, None)?;
        let child = |parent, class, text: String, style: i32, (x, y, w, hh), id: isize| CreateWindowExW(WINDOW_EX_STYLE(0), class, &HSTRING::from(text), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32), x, y, w, hh, Some(parent), Some(HMENU(id as _)), None, None);
        for g in 0..8 {
            let group = child(h, w!("STATIC"), format!("Group {g}"), 0, (10, 10 + g * 50, 860, 48), 100 + g as isize)?;
            for i in 0..15 { child(group, w!("BUTTON"), format!("Button {}", g * 15 + i), 0, (i * 57, 4, 55, 40), 1 + i as isize)?; }
        }
        child(h, w!("BUTTON"), "Agree".into(), BS_AUTOCHECKBOX, (10, 420, 100, 30), 200)?;
        child(h, w!("EDIT"), String::new(), ES_MULTILINE | WS_BORDER.0 as i32, (130, 420, 300, 60), 201)?;
        child(h, w!("BenchPad"), String::new(), WS_BORDER.0 as i32, (10, 500, 860, 100), 900)?;
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
    }
    Ok(())
}

fn open(d: &WinDesktop, on_screen: bool, slow: &[u64]) -> anyhow::Result<(Apps, Vec<i64>)> {
    let apps = Apps(slow.iter().enumerate().map(|(i, s)| Command::new(std::env::current_exe()?).args(["fixture", &format!("bench window {i}"), &on_screen.to_string(), &s.to_string()]).spawn()).collect::<Result<_, _>>()?);
    let find = |pid: u32| d.context().windows.into_iter().find(|w| w.pid == pid).map(|w| w.hwnd);
    let end = Instant::now() + 10_000 * MS;
    let win = apps.0.iter().map(|c| loop {
        if let Some(h) = find(c.id()) { break Ok(h); }
        anyhow::ensure!(Instant::now() < end, "the test window did not open");
        std::thread::sleep(20 * MS);
    }).collect::<Result<_, _>>()?;
    Ok((apps, win))
}

fn hwnd(h: i64) -> HWND { HWND(h as _) }

fn quiet(d: &Arc<WinDesktop>) -> anyhow::Result<()> {
    let gate = Gate::new();
    let run = |a: Action| d.execute(&a, &gate.permit()).unwrap();
    let (_apps, win) = open(d, false, &[0])?;
    let h = win[0];
    println!("{} windows listed; the test window has {} elements", d.context().windows.len(), d.inspect(h)?.len());
    bench("context", 300, |_| { d.context(); });
    bench("inspect, 125 elements", 60, |_| { d.inspect(h).unwrap(); });
    let all = d.inspect(h)?;
    let id = |role: &str| all.iter().find(|e| e.role == role).map(|e| e.id).unwrap_or_else(|| panic!("no {role}"));
    // A multi-line edit control reports itself as a document.
    let edit = id("document");
    bench("set element text (verified)", 60, |i| assert!(run(Action::SetElementText { hwnd: h, element: edit, text: format!("text number {i}") }).verified));
    let private = ["keepass".to_string()];
    bench("screenshot window", 40, |_| { d.screenshot(ShotTarget::Window { hwnd: h }, 1568, &private).unwrap(); });
    bench("screenshot monitor (not kept)", 40, |_| { d.screenshot(ShotTarget::Monitor { index: 0 }, 1568, &private).unwrap(); });
    let (stamp, _) = d.screenshot_since(ShotTarget::Window { hwnd: h }, 1568, &private, 0)?;
    let mut again = 0;
    bench("screenshot window, unchanged", 40, |_| again += usize::from(d.screenshot_since(ShotTarget::Window { hwnd: h }, 1568, &private, stamp).unwrap().1.is_some()));
    // Classic controls are now and then caught while they paint, which really is another picture.
    println!("pictures made although nothing changed: {again} of 40");
    std::thread::sleep(500 * MS);
    idle_cpu("idle CPU of the crate");
    println!("private memory: {:.1} MB", private_mb());
    Ok(())
}

fn pad_text(h: i64) -> String {
    let mut buf = vec![0u16; 8192];
    unsafe {
        let p = GetDlgItem(Some(hwnd(h)), 900).unwrap();
        let mut n = 0;
        // Answered only after everything typed so far has been handled.
        SendMessageTimeoutW(p, WM_GETTEXT, WPARAM(buf.len()), LPARAM(buf.as_mut_ptr() as isize), SMTO_NORMAL, 20_000, Some(&mut n));
        String::from_utf16_lossy(&buf[..n])
    }
}
fn clear_pad(h: i64) { unsafe { SendMessageW(GetDlgItem(Some(hwnd(h)), 900).unwrap(), WM_SETTEXT, None, Some(LPARAM(w!("").0 as isize))); } }

fn live(d: &Arc<WinDesktop>) -> anyhow::Result<()> {
    let gate = Gate::new();
    let start = Instant::now();
    let run = |a: Action| {
        if d.since_user_input().is_some_and(|t| t < start.elapsed()) || start.elapsed() > Duration::from_secs(55) { gate.cancel_all(); }
        d.execute(&a, &gate.permit()).unwrap_or_else(|e| panic!("{a:?}: {e:#}"))
    };
    let (_apps, win) = open(d, true, &[0, 4])?;
    let focus = |i: usize| Action::FocusWindow { hwnd: win[i], title: String::new() };
    bench("focus (verified)", 40, |i| assert!(run(focus(i % 2)).verified));
    run(focus(0));
    bench("focus, already in front", 40, |_| assert!(run(focus(0)).verified));
    bench("hotkey", 40, |_| { run(Action::Hotkey { keys: vec!["f24".into()] }); });
    bench("focused element", 60, |_| { d.focused_element().unwrap(); });
    bench("element at a point", 60, |_| { d.element_at(140, 160).unwrap(); });
    bench("move pointer (verified)", 60, |i| assert!(run(Action::MoveCursor { x: 200 + (i as i32 % 2) * 300, y: 300 }).verified));
    bench("click", 20, |_| { run(Action::Click { x: 300, y: 660, button: MouseButton::Left, count: 1 }); });
    let text = "Hello bookkeeper, aaaa 1122 नमस्ते café 😀! The quick brown fox jumps over the lazy dog. ".repeat(2);
    let (mut lost, chars) = (0, text.chars().count());
    for (w, name) in [(0, "type into a fast window"), (1, "type into a slow window (4 ms/char)")] {
        run(focus(w));
        bench(&format!("{name}, {chars} chars"), 4, |_| { clear_pad(win[w]); run(Action::TypeText { text: text.clone() }); if pad_text(win[w]) != text { lost += 1; } });
    }
    println!("typing runs with wrong text: {lost} of 8");
    run(focus(0));
    bench("scroll 30 notches", 10, |i| { run(Action::Scroll { x: 300, y: 660, dx: 0, dy: if i % 2 == 0 { 30 } else { -30 } }); });
    bench("drag", 10, |_| { run(Action::Drag { from: (200, 640), to: (500, 660) }); });
    let op = |op| Action::Window { op, hwnd: Some(win[0]) };
    let ops = [WindowOp::Maximize, WindowOp::Restore, WindowOp::SnapLeft, WindowOp::SnapRight, WindowOp::Minimize, WindowOp::Restore];
    let mut sure = 0;
    bench("window max/restore/snap/min", 30, |i| sure += usize::from(run(op(ops[i % 6])).verified));
    println!("window changes verified: {sure} of 30");
    let app = d.apps().iter().find(|a| a.name == "Character Map").cloned().expect("Character Map is installed");
    let mut opened = vec![];
    bench("launch Character Map (verified)", 6, |_| {
        let before: Vec<i64> = d.context().windows.iter().map(|w| w.hwnd).collect();
        assert!(run(Action::LaunchApp { app_id: app.id.clone(), name: app.name.clone() }).verified);
        opened.push(d.context().windows.into_iter().find(|w| w.app == "charmap" && !before.contains(&w.hwnd)).expect("a new window").hwnd);
    });
    bench("close (verified)", 6, |i| assert!(run(Action::Window { op: WindowOp::Close, hwnd: Some(opened[i]) }).verified));
    Ok(())
}

fn private_mb() -> f64 {
    let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), size_of_val(&c) as u32) }.ok().unwrap();
    c.PrivateUsage as f64 / 1048576.0
}

fn model(d: &Arc<WinDesktop>) -> anyhow::Result<()> {
    let gate = Gate::new();
    let (_apps, win) = open(d, true, &[0])?;
    let h = win[0];
    let guard = || if d.since_user_input().is_some() { Err(anyhow::anyhow!("stopped: the person is back")) } else { Ok(()) };
    guard()?;
    anyhow::ensure!(d.execute(&Action::FocusWindow { hwnd: h, title: String::new() }, &gate.permit())?.verified, "no focus");
    d.apps();
    let before = private_mb();
    let t = Instant::now();
    let all = d.changes(0, &[], Duration::ZERO)?;
    println!("first reading: {} elements, front {}, {:?}", all.elements.len(), all.front == Some(h), t.elapsed());
    std::thread::sleep(400 * MS);
    let mut v = d.changes(0, &[], Duration::ZERO)?.version;
    bench("inspect from the model", 300, |_| { d.inspect(h).unwrap(); });
    bench("changes, nothing new", 300, |_| { let c = d.changes(v, &[], Duration::ZERO).unwrap(); assert!(c.changed.is_empty() && c.added.is_empty(), "{:?} {:?}", c.changed, c.added); });
    let id = all.elements.iter().find(|e| e.name == "Button 0").expect("the button").id;
    bench("a change, until it is reported", 8, |i| {
        unsafe { PostMessageW(Some(hwnd(h)), WM_APP, WPARAM(i), LPARAM(0)) }.unwrap();
        let c = d.changes(v, &[], 3000 * MS).unwrap();
        v = c.version;
        assert!(c.added.is_empty() && c.removed.is_empty() && c.changed.len() == 1 && c.changed[0].id == id && c.changed[0].name == format!("Changed {i}"), "{c:?}");
    });
    guard()?;
    let own = std::env::current_exe()?.file_stem().unwrap().to_string_lossy().into_owned();
    assert!(d.changes(0, &[own], Duration::ZERO)?.elements.is_empty(), "a private window was read");
    d.changes(v, &[], Duration::ZERO)?;
    println!("model memory: {:.1} MB more than the {before:.1} MB before it", private_mb() - before);
    idle_cpu("CPU while following a still window");
    for _ in 0..115 { guard()?; std::thread::sleep(200 * MS); }
    idle_cpu("CPU after 34 s without a question");
    println!("memory then: {:.1} MB", private_mb());
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["fixture", title, on_screen, slow] => fixture(title, on_screen == "true", slow.parse()?),
        ["quiet"] => quiet(&WinDesktop::new()?),
        ["live"] => live(&WinDesktop::new()?),
        ["model"] => model(&WinDesktop::new()?),
        _ => anyhow::bail!("say quiet, live or model"),
    }
}
