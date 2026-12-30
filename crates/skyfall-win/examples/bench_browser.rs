//! The browser extension against Windows' own description of a page, in Edge with a throw-away profile on a desktop nobody sees.
//! cargo run -p skyfall-win --example bench_browser -- all
//! Edge finds the host through the registry of this account, so an entry is made for the test that is removed again and that
//! Windows forgets at the next start in any case. Nothing is run if there is one already.
use skyfall_core::*;
use skyfall_win::{WinDesktop, web};
use std::{io::{Read, Write}, net::TcpListener, path::{Path, PathBuf}, process::{Child, Command}, sync::{Arc, Mutex}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use windows::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, HANDLE},
    System::{Console::*, Registry::*, StationsAndDesktops::*, Threading::*},
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

const DESKTOP: &str = "skyfall-bench";
const KEY: PCWSTR = w!(r"Software\Google\Chrome\NativeMessagingHosts\app.skyfall.browser");
const MS: Duration = Duration::from_millis(1);

const ROWS: &str = r#"<!doctype html><title>skyfall rows</title><body style="font:20px sans-serif;margin:0"><p id=log style="position:fixed;top:0;right:0;margin:0;background:#fff">Pressed none</p><div id=all></div><script>
const press = (k) => (e) => { log.textContent = `Pressed ${k} ${e.isTrusted ? 'really' : 'by script'}`; fetch('/pressed?' + k + '&' + e.isTrusted) }
for (let k = 0; k < 400; k++) { const d = document.createElement('div'); d.style.cssText = 'height:60px'; d.append(`Item ${k} `); const b = document.createElement('button'); b.textContent = 'Add to cart'; b.onclick = press(k); d.append(b); all.append(d) }
const at = +new URLSearchParams(location.search).get('every')
if (at) { let n = 0; setInterval(() => { n = (n + 137) % 380; scrollTo({ top: n * 60, behavior: 'instant' }); fetch(`/scrolled?${n}&${Date.now()}`) }, at) }
</script>"#;
const FORM: &str = r#"<!doctype html><title>skyfall form</title><body style="font:20px sans-serif"><p id=log>Pressed none</p><button aria-label="Buy now">Continue</button>
<label>Name <input id=n oninput="log.textContent='Typed '+this.value"></label><label>Secret <input type=password value=hunter2></label><label>Shown <input autocomplete=current-password value=hunter3></label>
<label><input type=checkbox>Agree</label><div contenteditable role=textbox aria-label=Message style="border:1px solid;min-height:30px">old</div>
<select aria-label=Size><option>Small<option>Large</select><textarea aria-label=Area></textarea><button disabled>Off</button><p style="display:none">Hidden words</p><button><b>D</b>elete</button>
<my-box id=host></my-box><script>host.attachShadow({mode:'closed'}).innerHTML='<button>In the shadow</button>'</script>
<div style="height:80px;overflow:auto" id=box><div style="height:200px">Top of the box</div><p>Bottom of the box</p></div>
<iframe src="http://127.0.0.1:PORT/frame" style="width:300px;height:80px;border:3px solid;padding:5px"></iframe><div style="height:3000px"></div><p>Far below</p>"#;
const FRAME: &str = r#"<!doctype html><title>inner</title><body style="margin:0"><button onclick="this.textContent='Pressed inside';fetch('/pressed?inside&'+event.isTrusted)">Inside the frame</button>"#;

type Heard = Arc<Mutex<Vec<String>>>;
fn serve() -> (u16, Heard) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let heard = Heard::default();
    let theirs = heard.clone();
    std::thread::spawn(move || for mut s in l.incoming().flatten() {
        let heard = theirs.clone();
        std::thread::spawn(move || {
            let mut b = [0; 4096];
            let n = s.read(&mut b).unwrap_or(0);
            let path = String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or_default().to_owned();
            let page = match path.split('?').next().unwrap() { "/rows" => ROWS.into(), "/form" => FORM.replace("PORT", &port.to_string()), "/frame" => FRAME.into(), _ => { heard.lock().unwrap().push(path); String::new() } };
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
        });
    });
    (port, heard)
}

struct Edge(Child, PathBuf);
impl Drop for Edge {
    fn drop(&mut self) {
        let _ = Command::new("taskkill").args(["/F", "/T", "/PID", &self.0.id().to_string()]).output();
        let _ = self.0.wait();
        for _ in 0..20 { if std::fs::remove_dir_all(&self.1).is_ok() { break; } std::thread::sleep(100 * MS); }
    }
}
fn edge(data: &Path, url: &str, extension: bool) -> Edge {
    let exe = ["C:\\Program Files (x86)", "C:\\Program Files"].map(|p| PathBuf::from(p).join("Microsoft\\Edge\\Application\\msedge.exe")).into_iter().find(|p| p.exists()).unwrap();
    let profile = data.join(format!("profile-{extension}-{}", now()));
    let mut c = Command::new(exe);
    c.args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--mute-audio", "--disable-features=CalculateNativeWinOcclusion"]).arg(format!("--user-data-dir={}", profile.display()));
    if extension { c.arg(format!("--load-extension={}", web::folder(data).display())); }
    Edge(c.arg(url).spawn().unwrap(), profile)
}
fn now() -> u128 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() }

struct Entry(PathBuf);
impl Entry {
    fn new(data: PathBuf) -> Self {
        unsafe {
            let mut k = HKEY::default();
            assert_eq!(RegOpenKeyExW(HKEY_CURRENT_USER, KEY, None, KEY_READ, &mut k), ERROR_FILE_NOT_FOUND, "the extension is set up on this PC; not touching that");
            RegCreateKeyExW(HKEY_CURRENT_USER, KEY, None, None, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, None, &mut k, None).ok().unwrap();
            let _ = RegCloseKey(k);
        }
        web::allow(&data).unwrap();
        assert!(web::allowed(&data));
        Self(data)
    }
}
impl Drop for Entry { fn drop(&mut self) { web::forbid(&self.0).unwrap(); println!("registry entry removed"); } }

struct Rig { d: Arc<WinDesktop>, gate: Arc<Gate> }
impl Rig {
    fn page(&self, title: &str) -> i64 {
        let end = Instant::now() + 30_000 * MS;
        loop {
            // Whatever else Edge shows lies on top on this desktop, where nothing can be in front.
            if let Some(w) = self.d.context().windows.iter().find(|w| w.title.starts_with(title)) { return w.hwnd; }
            assert!(Instant::now() < end, "no page: {:?}", self.d.context().windows);
            std::thread::sleep(100 * MS);
        }
    }
    fn look(&self, since: u64) -> Changes { self.d.changes(since, &[], Duration::ZERO).unwrap() }
    fn find(&self, name: &str) -> UiElement {
        let end = Instant::now() + 4000 * MS;
        loop {
            let c = self.look(0);
            if let Some(e) = c.elements.iter().find(|e| e.name == name && e.role != "text").or_else(|| c.elements.iter().find(|e| e.name == name)) { return e.clone(); }
            if Instant::now() > end { for e in &c.elements { println!("{e:?}"); } panic!("no {name}"); }
            std::thread::sleep(20 * MS);
        }
    }
    fn act(&self, a: Action) -> anyhow::Result<Outcome> { self.d.execute(&a, &self.gate.permit()) }
}

fn stats(name: &str, mut v: Vec<f64>) {
    v.sort_by(f64::total_cmp);
    let p = |q: f64| v[((v.len() as f64 * q).ceil() as usize).clamp(1, v.len()) - 1];
    println!("{name:<44} n={:<3} P50 {:>7.1}  P95 {:>7.1}  max {:>7.1} ms", v.len(), p(0.5), p(0.95), v[v.len() - 1]);
}

/// The page scrolls by itself, so that both ways see the same. As after an action, whoever asks waits for what is new.
fn seen(r: &Rig, heard: &Heard, how: &str) {
    let h = r.page("skyfall rows");
    let mut times = vec![];
    r.look(0);
    heard.lock().unwrap().clear();
    while times.len() < 20 {
        let Some(s) = heard.lock().unwrap().pop().filter(|s| s.starts_with("/scrolled")) else { std::thread::sleep(MS); continue };
        let (n, at) = s["/scrolled?".len()..].split_once('&').unwrap();
        let (want, at) = (format!("Item {n}"), at.parse::<u128>().unwrap());
        // Any action marks what was read as out of date, also one that fails.
        let _ = r.act(Action::CreateFolder { path: "nowhere".into() });
        while !r.look(0).elements.iter().any(|e| e.name.trim() == want) { if now() - at > 3000 { println!("{how}: {want} not seen in 3 s"); break; } std::thread::sleep(2 * MS); }
        times.push((now() - at) as f64);
    }
    stats(&format!("{how}: scrolled until known"), times);
    let (mut asks, mut els) = (vec![], 0);
    for _ in 0..20 { let _ = r.act(Action::CreateFolder { path: "nowhere".into() }); let t = Instant::now(); els = r.look(0).elements.len(); asks.push(t.elapsed().as_secs_f64() * 1e3); std::thread::sleep(100 * MS); }
    stats(&format!("{how}: asking after an action ({els} rows)"), asks);
    let _ = h;
}

/// Buttons that are all called the same: is it always the one that was meant?
fn presses(r: &Rig, heard: &Heard, how: &str, scroll: bool) {
    let h = r.page("skyfall rows");
    let (mut right, mut wrong, mut none, mut real, mut said, mut times, mut scrolls) = (0, 0, 0, 0, 0, vec![], vec![]);
    let all = 40;
    for i in 0..all {
        if scroll && i % 4 == 0 {
            let c = r.look(0);
            let (x, y) = c.elements.iter().find(|e| e.role == "document").unwrap().rect.center();
            let t = Instant::now();
            let o = r.act(Action::Scroll { x, y, dx: 0, dy: if i % 32 < 16 { 13 } else { -11 } }).unwrap();
            assert!(o.verified, "{o:?}");
            scrolls.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let els = r.look(0).elements;
        let items: Vec<(&str, u32)> = els.windows(2).filter(|w| w[0].name.starts_with("Item ") && w[1].name == "Add to cart").map(|w| (w[0].name.trim(), w[1].id)).collect();
        let (item, id) = items[(i * 7 + 3) % items.len()];
        let k = item["Item ".len()..].to_owned();
        heard.lock().unwrap().clear();
        let t = Instant::now();
        let o = r.act(Action::InvokeElement { hwnd: h, element: id });
        times.push(t.elapsed().as_secs_f64() * 1e3);
        if o.as_ref().is_ok_and(|o| o.verified) { said += 1; }
        if let Err(e) = &o { println!("{how}: {e:#}"); }
        let end = Instant::now() + 1000 * MS;
        let got = loop { if let Some(s) = heard.lock().unwrap().iter().find(|s| s.starts_with("/pressed")) { break Some(s.clone()); } if Instant::now() > end { break None; } std::thread::sleep(MS); };
        match got { Some(s) if s == format!("/pressed?{k}&true") => { right += 1; real += 1; } Some(s) if s == format!("/pressed?{k}&false") => right += 1, Some(_) => wrong += 1, None => none += 1 }
    }
    println!("{how}: {all} presses among same names: {right} right ({real} as if by hand, {said} confirmed by the page), {wrong} wrong, {none} missing");
    stats(&format!("{how}: one press"), times);
    if !scrolls.is_empty() { stats(&format!("{how}: one scroll"), scrolls); }
}

fn form(r: &Rig, heard: &Heard) {
    let h = r.page("skyfall form");
    r.find("Inside the frame");
    let els = r.look(0).elements;
    for e in &els { println!("{}{} {} {:?} = {:?} {:?}{}{}", "  ".repeat(e.depth.into()), e.id, e.role, e.name, e.value, e.rect, if e.is_password { " pw" } else { "" }, if e.enabled { "" } else { " off" }); }
    assert!(!format!("{els:?}").contains("hunter") && !format!("{els:?}").contains("Hidden words"));
    let id = |n: &str| r.find(n).id;
    let set = |n: &str, t: &str| r.act(Action::SetElementText { hwnd: h, element: id(n), text: t.into() });
    assert!(set("Name", "Zoë ünï").unwrap().verified && r.find("Typed Zoë ünï").role == "text");
    assert!(set("Message", "two words").unwrap().verified && set("Area", "a\nb").unwrap().verified && set("Size", "large").unwrap().verified);
    assert_eq!((r.find("Message").value.as_deref(), r.find("Size").value.as_deref()), (Some("two words"), Some("Large")));
    println!("no such choice: {:#}", set("Size", "Huge").unwrap_err());
    println!("password: {:#}", set("Secret", "x").unwrap_err());
    println!("password made readable: {:#}", set("Shown", "x").unwrap_err());
    let press = |n: &str| r.act(Action::InvokeElement { hwnd: h, element: id(n) });
    println!("agree: {:?}", press("Agree").unwrap());
    assert_eq!(r.find("Agree").value.as_deref(), Some("on"));
    println!("a part of a button: {:#}", press("Continue").unwrap_err());
    println!("disabled: {:#}", press("Off").unwrap_err());
    println!("in a closed shadow root: {:?}", press("In the shadow").unwrap());
    println!("in a frame of another site: {:?}", press("Inside the frame").map_err(|e| e.to_string()));
    std::thread::sleep(200 * MS);
    println!("the frame heard {:?}", heard.lock().unwrap());
    let r1 = r.find("Top of the box").rect.center();
    assert!(r.act(Action::Scroll { x: r1.0, y: r1.1, dx: 0, dy: 5 }).unwrap().verified);
    r.find("Bottom of the box");
    assert!(!r.look(0).elements.iter().any(|e| e.name == "Far below"));
    let (x, y) = els[els.iter().position(|e| e.role == "document").unwrap()].rect.center();
    assert!(r.act(Action::Scroll { x, y, dx: 0, dy: 100 }).unwrap().verified);
    assert!(r.look(0).elements.iter().any(|e| e.name == "Far below"));
    let o = r.act(Action::Scroll { x, y, dx: 0, dy: 5 }).unwrap();
    assert!(!o.verified, "{o:?}");
    println!("form: all right");
}

fn main() {
    if web::is_host() { return web::host().unwrap(); }
    let what = std::env::args().nth(1).unwrap_or("all".into());
    if std::env::var_os("SKYFALL_HIDDEN").is_none() { return hidden(&what); }
    // Never in the way: without a desktop of its own this must not run.
    let data = std::env::temp_dir().join(format!("skyfall-browser-{}", std::process::id()));
    std::fs::create_dir_all(&data).unwrap();
    let (port, heard) = serve();
    let url = |p: &str| format!("http://localhost:{port}/{p}");
    let r = Rig { d: WinDesktop::new().unwrap(), gate: Gate::new() };
    {
        let _entry = Entry::new(data.clone());
        let on = |p: &str| {
            let e = edge(&data, &url(p), true);
            let t = Instant::now();
            while web::web().browsers().is_empty() && t.elapsed() < 20_000 * MS { std::thread::sleep(20 * MS); }
            println!("connected: {:?} after {:?}", web::web().browsers(), t.elapsed());
            std::thread::sleep(1500 * MS);
            e
        };
        if ["all", "form"].contains(&&*what) { let _e = on("form"); form(&r, &heard); }
        if ["all", "seen"].contains(&&*what) { let _e = on("rows?every=2500"); seen(&r, &heard, "extension"); }
        if ["all", "press"].contains(&&*what) { let _e = on("rows"); presses(&r, &heard, "extension", true); }
    }
    if ["all", "seen", "old"].contains(&&*what) { let _e = edge(&data, &url("rows?every=2500"), false); r.page("skyfall rows"); std::thread::sleep(3000 * MS); seen(&r, &heard, "Windows"); }
    if ["all", "press", "old"].contains(&&*what) { let _e = edge(&data, &url("rows"), false); r.page("skyfall rows"); std::thread::sleep(3000 * MS); presses(&r, &heard, "Windows", false); }
    let _ = std::fs::remove_dir_all(&data);
}

/// Starts this again on a desktop of its own, which Edge then shares.
fn hidden(what: &str) {
    unsafe {
        let _desk = CreateDesktopW(&HSTRING::from(DESKTOP), None, None, Default::default(), 0x1000_0000, None).unwrap();
        std::env::set_var("SKYFALL_HIDDEN", "1");
        let mut line: Vec<u16> = format!("\"{}\" {what}", std::env::current_exe().unwrap().display()).encode_utf16().chain([0]).collect();
        let mut name: Vec<u16> = DESKTOP.encode_utf16().chain([0]).collect();
        let std = |h| GetStdHandle(h).unwrap_or(HANDLE::default());
        let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(name.as_mut_ptr()), dwFlags: STARTF_USESTDHANDLES, hStdInput: std(STD_INPUT_HANDLE), hStdOutput: std(STD_OUTPUT_HANDLE), hStdError: std(STD_ERROR_HANDLE), ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, true, Default::default(), None, None, &si, &mut pi).unwrap();
        WaitForSingleObject(pi.hProcess, INFINITE);
        let mut code = 0;
        let _ = GetExitCodeProcess(pi.hProcess, &mut code);
        std::process::exit(code as i32);
    }
}
