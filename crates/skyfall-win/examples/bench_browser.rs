//! What the browser extension tells of a page, how fast and how exactly, in headless Edge with a throw-away profile, on a desktop of its own.
//! Nothing here can focus a window, click or type (`web::unseen`); the press itself is therefore not part of it,
//! and neither is Windows' own description, which is only kept up to date for windows that are shown.
//! cargo run -p skyfall-win --example bench_browser -- all
//! Edge finds the host through the registry of this account, so an entry is made for the test that is removed again and that
//! Windows forgets at the next start in any case. Nothing is run if there is one already.
use skyfall_core::*;
use skyfall_win::web;
use std::{io::{Read, Write}, net::TcpListener, path::{Path, PathBuf}, process::{Child, Command}, sync::{Arc, Mutex, atomic::{AtomicU32, Ordering::SeqCst}}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use windows::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, HANDLE},
    System::{Console::*, Registry::*, StationsAndDesktops::*, Threading::*},
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

const DESKTOP: &str = "skyfall-bench";
const KEY: PCWSTR = w!(r"Software\Google\Chrome\NativeMessagingHosts\app.skyfall.browser");
const MS: Duration = Duration::from_millis(1);

const ROWS: &str = r#"<!doctype html><title>skyfall rows</title><body style="font:20px sans-serif;margin:0"><p id=log style="position:fixed;top:0;right:0;margin:0;background:#fff">Pressed none</p><div id=all></div><script>
document.addEventListener('focusin', (e) => fetch('/focused?' + e.target.parentNode.firstChild.data.trim().slice(5)))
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

/// The browser of the moment, for the watchdog.
static EDGE: AtomicU32 = AtomicU32::new(0);
struct Edge(Child, PathBuf);
impl Drop for Edge {
    fn drop(&mut self) {
        let _ = Command::new("taskkill").args(["/F", "/T", "/PID", &self.0.id().to_string()]).output();
        let _ = self.0.wait();
        for _ in 0..20 { if std::fs::remove_dir_all(&self.1).is_ok() { break; } std::thread::sleep(100 * MS); }
    }
}
fn edge(data: &Path, url: &str) -> Edge {
    let exe = ["C:\\Program Files (x86)", "C:\\Program Files"].map(|p| PathBuf::from(p).join("Microsoft\\Edge\\Application\\msedge.exe")).into_iter().find(|p| p.exists()).unwrap();
    let profile = data.join(format!("profile-{}", now()));
    let mut c = Command::new(exe);
    c.args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--mute-audio", "--headless=new", "--window-size=1200,900"]).arg(format!("--user-data-dir={}", profile.display()));
    c.arg(format!("--load-extension={}", web::folder(data).display()));
    let e = Edge(c.arg(url).spawn().unwrap(), profile);
    EDGE.store(e.0.id(), SeqCst);
    e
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

struct Rig { h: i64, gate: Arc<Gate> }
impl Rig {
    fn new(title: &str) -> Self {
        let end = Instant::now() + 15_000 * MS;
        loop {
            if let Some(h) = web::unseen::window(title) { return Self { h, gate: Gate::new() }; }
            assert!(Instant::now() < end, "no page");
            std::thread::sleep(50 * MS);
        }
    }
    fn rows(&self) -> Vec<(UiElement, web::Ref)> { web::unseen::rows(self.h).unwrap_or_default() }
    fn find(&self, name: &str) -> (UiElement, web::Ref) {
        let end = Instant::now() + 4000 * MS;
        loop {
            let all = self.rows();
            if let Some(r) = all.iter().find(|r| r.0.name == name && r.0.role != "text").or_else(|| all.iter().find(|r| r.0.name == name)) { return r.clone(); }
            if Instant::now() > end { for r in &all { println!("{:?}", r.0); } panic!("no {name}"); }
            std::thread::sleep(20 * MS);
        }
    }
    fn scroll(&self, at: (i32, i32), dy: f64) -> Option<bool> { web::web().scroll(self.h, at, (0.0, dy), &self.gate.permit()).unwrap() }
}

fn stats(name: &str, mut v: Vec<f64>) {
    v.sort_by(f64::total_cmp);
    let p = |q: f64| v[((v.len() as f64 * q).ceil() as usize).clamp(1, v.len()) - 1];
    println!("{name:<44} n={:<3} P50 {:>7.1}  P95 {:>7.1}  max {:>7.1} ms", v.len(), p(0.5), p(0.95), v[v.len() - 1]);
}

/// The page scrolls by itself, and says when: how long until `names` has what is new?
fn seen(heard: &Heard, how: &str, mut names: impl FnMut() -> Vec<String>) {
    let (mut times, mut asks, mut late) = (vec![], vec![], 0);
    names();
    heard.lock().unwrap().clear();
    for _ in 0..12 {
        let s = loop { if let Some(s) = heard.lock().unwrap().pop().filter(|s| s.starts_with("/scrolled")) { break s; } std::thread::sleep(MS); };
        let (n, at) = s["/scrolled?".len()..].split_once('&').unwrap();
        let (want, at) = (format!("Item {n}"), at.parse::<u128>().unwrap());
        loop {
            let t = Instant::now();
            let all = names();
            asks.push(t.elapsed().as_secs_f64() * 1e3);
            if all.iter().any(|e| e.trim() == want) { times.push((now() - at) as f64); break; }
            if now() - at > 2000 { late += 1; break; }
            std::thread::sleep(2 * MS);
        }
    }
    println!("{how}: {late} of 12 not known within 2 s");
    if !times.is_empty() { stats(&format!("{how}: scrolled until known"), times); }
    stats(&format!("{how}: one reading"), asks);
}

/// Buttons that are all called the same: does the page take the one that was meant? The page itself tells which got the focus.
fn exact(r: &Rig, heard: &Heard) {
    let (mut right, mut wrong, mut none, mut times, mut scrolls) = (0, 0, 0, vec![], vec![]);
    let all = 100;
    for i in 0..all {
        if i % 4 == 0 {
            let at = r.rows()[0].0.rect.center();
            let t = Instant::now();
            assert_eq!(r.scroll(at, if i % 40 < 24 { 1300.0 } else { -900.0 }), Some(true));
            scrolls.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let rows = r.rows();
        let items: Vec<_> = rows.iter().filter(|b| b.0.name == "Add to cart").filter_map(|b| rows.iter().find(|t| t.0.name.starts_with("Item ") && (t.0.rect.center().1 - b.0.rect.center().1).abs() < 15).map(|t| (t.0.name.trim()[5..].to_owned(), b.1.clone()))).collect();
        let (k, b) = &items[(i * 7 + 3) % items.len()];
        heard.lock().unwrap().clear();
        let t = Instant::now();
        let ready = b.ask("press", "Add to cart", "").unwrap();
        times.push(t.elapsed().as_secs_f64() * 1e3);
        assert!(ready["focused"] == true && ready["point"].is_array(), "{ready}");
        let end = Instant::now() + 1000 * MS;
        let got = loop { if let Some(s) = heard.lock().unwrap().iter().find(|s| s.starts_with("/focused")) { break Some(s.clone()); }
            if Instant::now() > end { break None; } std::thread::sleep(MS); };
        match got { Some(s) if s == format!("/focused?{k}") => right += 1, Some(_) => wrong += 1, None => none += 1 }
    }
    println!("exact element among same names: {all} asked, {right} right, {wrong} wrong, {none} not told");
    stats("getting an element ready for the press", times);
    stats("one scroll, answered by the page", scrolls);
}

fn form(r: &Rig) {
    r.find("Inside the frame");
    let rows = r.rows();
    for (e, _) in &rows { println!("{}{} {:?} = {:?} {:?}{}{}", "  ".repeat(e.depth.into()), e.role, e.name, e.value, e.rect, if e.is_password { " pw" } else { "" }, if e.enabled { "" } else { " off" }); }
    let all = format!("{:?}", rows.iter().map(|r| &r.0).collect::<Vec<_>>());
    assert!(!all.contains("hunter") && !all.contains("Hidden words"));
    let set = |n: &str, t: &str| r.find(n).1.ask("text", n, t);
    for (n, t) in [("Name", "Zoë ünï"), ("Message", "two words"), ("Area", "a\nb"), ("Size", "large")] { assert_eq!(set(n, t).unwrap()["done"], true, "{n}"); }
    assert_eq!((r.find("Name").0.value.as_deref(), r.find("Message").0.value.as_deref(), r.find("Size").0.value.as_deref()), (Some("Zoë ünï"), Some("two words"), Some("Large")));
    for (n, t) in [("Size", "Huge"), ("Secret", "x"), ("Shown", "x")] { println!("refused: {:#}", set(n, t).unwrap_err()); }
    for n in ["Agree", "Delete", "In the shadow", "Inside the frame"] { assert!(r.find(n).1.ask("press", n, "").unwrap()["point"].is_array(), "{n}"); }
    println!("refused: {:#}", r.find("Off").1.ask("press", "Off", "").unwrap_err());
    println!("refused: {:#}", r.find("Agree").1.ask("press", "Something else", "").unwrap_err());
    assert_eq!(r.scroll(r.find("Top of the box").0.rect.center(), 200.0), Some(true));
    r.find("Bottom of the box");
    assert!(!r.rows().iter().any(|e| e.0.name == "Far below"));
    let at = rows[0].0.rect.center();
    assert_eq!(r.scroll(at, 9000.0), Some(true));
    r.find("Far below");
    assert_eq!(r.scroll(at, 500.0), Some(false), "the page is at its end");
    println!("form: all right");
}

/// On the desktop made for this and no other.
fn alone() -> bool {
    let (mut name, mut n) = ([0u16; 64], 0);
    let ok = unsafe { GetUserObjectInformationW(HANDLE(GetThreadDesktop(GetCurrentThreadId()).unwrap().0), UOI_NAME, Some(name.as_mut_ptr().cast()), 128, Some(&mut n)) }.is_ok();
    ok && String::from_utf16_lossy(&name).trim_end_matches('\0') == DESKTOP
}

fn main() {
    if web::is_host() { return web::host().unwrap(); }
    let what = std::env::args().nth(1).unwrap_or("all".into());
    if !alone() { return hidden(&what); }
    web::unseen::start();
    let data = std::env::temp_dir().join(format!("skyfall-browser-{}", std::process::id()));
    std::fs::create_dir_all(&data).unwrap();
    let (port, heard) = serve();
    let url = |p: &str| format!("http://localhost:{port}/{p}");
    let has = |w: &str| what == "all" || what == w;
    {
        let entry = Entry::new(data.clone());
        // Whatever hangs, the entry and the browser go.
        let theirs = data.clone();
        std::thread::spawn(move || { std::thread::sleep(100_000 * MS); println!("took too long"); drop(Entry(theirs)); let _ = Command::new("taskkill").args(["/F", "/T", "/PID", &EDGE.load(SeqCst).to_string()]).output(); std::process::exit(1) });
        let on = |p: &str| {
            let e = edge(&data, &url(p));
            let t = Instant::now();
            while web::web().browsers().is_empty() && t.elapsed() < 15_000 * MS { std::thread::sleep(20 * MS); }
            println!("connected: {:?} after {:?}", web::web().browsers(), t.elapsed());
            std::thread::sleep(1000 * MS);
            e
        };
        if has("form") { let _e = on("form"); form(&Rig::new("skyfall form")); }
        if has("seen") { let _e = on("rows?every=2500"); let r = Rig::new("skyfall rows"); seen(&heard, "extension", || r.rows().into_iter().map(|r| r.0.name).collect()); }
        if has("exact") { let _e = on("rows"); exact(&Rig::new("skyfall rows"), &heard); }
        drop(entry);
    }
    let _ = std::fs::remove_dir_all(&data);
}

/// Starts this again on a desktop of its own, which Edge then shares.
fn hidden(what: &str) {
    unsafe {
        let _desk = CreateDesktopW(&HSTRING::from(DESKTOP), None, None, Default::default(), 0x1000_0000, None).unwrap();
        let mut line: Vec<u16> = format!("\"{}\" {what}", std::env::current_exe().unwrap().display()).encode_utf16().chain([0]).collect();
        let mut name: Vec<u16> = DESKTOP.encode_utf16().chain([0]).collect();
        let std = |h| GetStdHandle(h).unwrap_or_default();
        let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(name.as_mut_ptr()), dwFlags: STARTF_USESTDHANDLES, hStdInput: std(STD_INPUT_HANDLE), hStdOutput: std(STD_OUTPUT_HANDLE), hStdError: std(STD_ERROR_HANDLE), ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, true, Default::default(), None, None, &si, &mut pi).unwrap();
        WaitForSingleObject(pi.hProcess, INFINITE);
        let mut code = 0;
        let _ = GetExitCodeProcess(pi.hProcess, &mut code);
        std::process::exit(code as i32);
    }
}
