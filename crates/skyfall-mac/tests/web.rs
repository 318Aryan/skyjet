//! Uses Chromium with the extension, and Safari without, for real, so it runs only when asked to. It opens nothing but pages that it serves itself.
#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    // The browser starts this same program for the extension.
    if skyfall_mac::web::is_host() { if let Err(e) = skyfall_mac::web::host() { eprintln!("{e:#}"); std::process::exit(1); } return; }
    let (Some(_), Some(chromium)) = (std::env::var_os("SKYJET_LIVE"), std::env::var_os("SKYJET_CHROMIUM")) else { println!("web: not asked for"); return };
    tracing_subscriber::fmt().with_ansi(false).init();
    let mtm = objc2::MainThreadMarker::new().unwrap();
    let _app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    std::thread::spawn(move || std::process::exit(match std::panic::catch_unwind(|| mac::run(chromium)) { Ok(0) => 0, _ => 1 }));
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(400));
        println!("web: FAIL it hangs");
        std::process::exit(1);
    });
    objc2_core_foundation::CFRunLoop::run();
}

#[cfg(target_os = "macos")]
mod mac {
    use skyfall_core::*;
    use skyfall_mac::{WinDesktop, hotkeys, web};
    use std::{ffi::OsString, io::{Read, Write}, os::unix::fs::PermissionsExt, path::PathBuf, process::{Command, Stdio}, sync::atomic::{AtomicU32, Ordering::SeqCst}, time::{Duration, Instant}};

    fn wait(s: u64, ok: impl Fn() -> bool) -> bool { let t = Instant::now(); while t.elapsed().as_secs() < s { if ok() { return true; } std::thread::sleep(Duration::from_millis(100)); } false }

    /// A site of its own, whose pages carry its name.
    fn serve(name: &'static str) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let site = format!("127.0.0.1:{}", l.local_addr().unwrap().port());
        let url = format!("http://{site}/");
        std::thread::spawn(move || for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let mut b = [0; 4096];
            let n = s.read(&mut b).unwrap_or(0);
            let path = String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or("/").trim_start_matches('/').to_owned();
            let page = format!("<title>{name}{path} - {site}</title><h1>Top of {name}{path}</h1><label>Name <input id=n oninput=\"o.textContent='Typed '+value\"></label><p id=o>Nothing typed</p>\
                <label>Password <input type=password id=p value=hunter2></label><button onclick=\"b.textContent='It was pressed'\">Show</button><p id=b></p><a href=\"/far\">A far link</a><div style=\"height:3000px\"></div><p>Bottom of {name}{path}</p>");
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
        });
        url
    }

    pub fn run(chromium: OsString) -> u32 {
        let failed = AtomicU32::new(0);
        let check = |what: &str, ok: bool, more: String| { println!("web: {} {what} {more}", if ok { "PASS" } else { failed.fetch_add(1, SeqCst); "FAIL" }); ok };
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let (data, profile) = (std::env::temp_dir().join("skyjet-web"), home.join("Library/Application Support/Chromium"));
        std::fs::create_dir_all(&profile).unwrap();
        web::allow(&data).unwrap();
        let entry = profile.join("NativeMessagingHosts/app.skyfall.browser.json");
        check("the browser's entry is there and private", web::allowed(&data) && std::fs::metadata(&entry).is_ok_and(|m| m.permissions().mode() & 0o777 == 0o600), std::fs::read_to_string(&entry).unwrap_or_default());

        let gate = Gate::new();
        let d = WinDesktop::new().unwrap();
        let _stop = hotkeys::spawn_stop_thread("Ctrl+Alt+Backspace", || {}).unwrap();
        check("the emergency stop listens", wait(5, hotkeys::ready), String::new());
        let act = |a: Action| d.execute(&a, &gate.permit());
        let show = |r: &anyhow::Result<Outcome>| match r { Ok(o) => format!("{} (verified {}) {}", o.detail, o.verified, o.data), Err(e) => format!("{e:#}") };
        let keys = |k: &str| act(Action::Hotkey { keys: k.split('+').map(str::to_owned).collect() });
        let front = || d.context().windows.into_iter().find(|w| w.foreground);
        let open = |url: &str| act(Action::OpenUrl { url: url.into() });
        let went = |r: &anyhow::Result<Outcome>, how: &str| r.as_ref().is_ok_and(|o| o.verified && o.data["opened_in"] == how);
        // What the extension tells, and nobody else.
        let told = || web::web().tabs();
        let shows = |url: &str| told().iter().any(|t| t.active && t.address == url);
        let all = || told().into_iter().map(|t| (t.address, t.active)).collect::<Vec<_>>();
        let active = |url: &str| d.tabs().iter().any(|t| t.active && t.address == url);
        let (shop, notes, secret) = (serve("Shop"), serve("Notes"), serve("Secret"));

        let start = |args: &[&str]| Command::new(&chromium).args(["--no-first-run", "--no-default-browser-check", "--use-mock-keychain", "--disable-sync"]).arg(format!("--load-extension={}", web::folder(&data).display())).args(args).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let mut browser = start(&[]);
        let t = Instant::now();
        check("the extension connects", wait(60, || web::web().browsers() == ["chromium"]), format!("{:?} after {} ms", web::web().browsers(), t.elapsed().as_millis()));
        if !wait(20, || front().is_some_and(|w| w.app == "chromium")) {
            // macOS does not always bring a program to the front that another one starts.
            println!("web: the browser stayed behind: {:?}", d.context().windows);
            if let Some(w) = d.context().windows.into_iter().find(|w| w.app == "chromium") { println!("web: {}", show(&act(Action::FocusWindow { hwnd: w.hwnd, title: String::new() }))); }
        }
        let w0 = front().map_or(0, |w| w.hwnd);
        // Who is in front, as the system itself and as Skyjet tell it, while the address opens.
        let r = std::thread::scope(|s| {
            s.spawn(|| {
                let (t, mut last) = (Instant::now(), String::new());
                while t.elapsed().as_secs() < 4 {
                    let ask = |a: &[&str]| Command::new("/usr/bin/lsappinfo").args(a).output().map_or(String::new(), |o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
                    let now = format!("system {} / Skyjet {:?}", ask(&["info", "-only", "name", &ask(&["front"])]), d.context().windows.iter().find(|w| w.foreground).map(|w| (w.hwnd, w.app.clone())));
                    if now != last { println!("web: in front after {} ms: {now}", t.elapsed().as_millis()); last = now; }
                    std::thread::sleep(Duration::from_millis(30));
                }
            });
            open(&shop)
        });
        check("an empty tab is used", r.as_ref().is_ok_and(|o| o.verified) && wait(5, || { let t = d.tabs(); t.iter().filter(|t| t.hwnd == w0).count() == 1 && active(&shop) }), format!("{} {:?}", show(&r), d.tabs()));
        let _ = start(&[&notes]).wait();
        check("it lists the tabs", wait(20, || { let t = told(); t.len() == 2 && [&shop, &notes].iter().all(|u| t.iter().any(|t| t.address == **u)) }), format!("{:?} {:?}", all(), d.tabs()));
        println!("web: windows {:?}", d.context().windows);
        let Some(w) = d.context().windows.into_iter().find(|w| w.app == "chromium") else { check("a window", false, String::new()); return 1 };
        let r = act(Action::FocusWindow { hwnd: w.hwnd, title: d.tabs().iter().find(|t| t.address == shop).map(|t| t.title.clone()).unwrap_or_default() });
        check("go to a tab by its title", r.as_ref().is_ok_and(|o| o.verified) && wait(3, || shows(&shop)), show(&r));
        let r = open(&notes);
        check("a site that is open gets its tab, not a new one", went(&r, "existing_tab") && shows(&notes) && told().len() == 2, format!("{} {:?}", show(&r), all()));

        check("the page is read through the extension", wait(5, || web::web().read(w.hwnd).is_some()), format!("{:?}", front()));
        let text = d.page_text(w.hwnd).unwrap_or_default();
        check("the whole text, without the password", web::web().whole(w.hwnd).is_some_and(|t| t.text(false) == text) && text.contains("Top of Notes") && text.contains("Bottom of Notes") && !text.contains("hunter2"), format!("{text:?}"));
        let links = d.links(w.hwnd).unwrap_or_default();
        check("the links", links == [("A far link".to_owned(), format!("{notes}far"))], format!("{links:?}"));
        let find = |role: &str, name: &str| d.inspect(w.hwnd).unwrap_or_default().into_iter().find(|e| e.role == role && e.name.contains(name));
        let name = find("edit", "Name");
        check("find a field", name.is_some(), format!("{name:?}"));
        if let Some(n) = name {
            let r = act(Action::SetElementText { hwnd: w.hwnd, element: n.id, text: "Asha नमस्ते".into() });
            check("fill a field", r.as_ref().is_ok_and(|o| o.verified) && d.page_text(w.hwnd).is_ok_and(|t| t.contains("Typed Asha नमस्ते")), show(&r));
        }
        let password = d.inspect(w.hwnd).unwrap_or_default().into_iter().find(|e| e.is_password);
        check("the password field is known and not read", password.as_ref().is_some_and(|p| p.value.is_none()), format!("{password:?}"));
        if let Some(p) = password { let r = act(Action::SetElementText { hwnd: w.hwnd, element: p.id, text: "abc".into() }); check("the password field is refused", r.as_ref().is_err_and(|e| e.to_string().contains("password")), show(&r)); }
        if let Some(b) = find("button", "Show") {
            let r = act(Action::InvokeElement { hwnd: w.hwnd, element: b.id });
            check("press a button", r.as_ref().is_ok_and(|o| o.verified) && d.page_text(w.hwnd).is_ok_and(|t| t.contains("It was pressed")), format!("{} {:?}", show(&r), b.rect));
        } else { check("find a button", false, String::new()); }
        let far = format!("{notes}far");
        let r = open(&far);
        check("the same site goes on in its tab", went(&r, "same_tab") && wait(5, || shows(&far) && told().len() == 2), format!("{} {:?}", show(&r), all()));
        let r = keys("ctrl+w");
        check("close a tab", r.is_ok() && wait(5, || told().len() == 1 && shows(&shop)), format!("{} {:?}", show(&r), all()));

        // Of a private window the extension is not told, so macOS describes it.
        let _ = start(&["--incognito", &secret]).wait();
        let private = || d.context().windows.into_iter().find(|p| p.app == "chromium" && p.hwnd != w.hwnd && p.title.contains("Secret"));
        if check("a private window opens", wait(20, || private().is_some()), format!("{:?}", d.context().windows)) {
            let p = private().unwrap();
            wait(10, || d.page_text(p.hwnd).is_ok_and(|t| t.contains("Bottom of Secret")));
            let text = d.page_text(p.hwnd).unwrap_or_default();
            check("a private window is read, without the extension and the password", web::web().read(p.hwnd).is_none() && text.contains("Top of Secret") && text.contains("Bottom of Secret") && !text.contains("hunter2"), format!("{text:?}"));
            let links = d.links(p.hwnd).unwrap_or_default();
            check("its links", links.contains(&("A far link".to_owned(), format!("{secret}far"))), format!("{links:?}"));
            check("the extension does not tell of it", web::web().tabs().iter().all(|t| t.address != secret), String::new());
            let r = act(Action::Window { op: WindowOp::Close, hwnd: Some(p.hwnd) });
            check("close it", r.is_ok(), show(&r));
        }

        web::forbid(&data).unwrap();
        check("taking the extension back ends it", wait(5, || web::web().browsers().is_empty()) && !entry.exists() && !web::folder(&data).exists(), format!("{:?}", web::web().browsers()));
        let _ = Command::new("/bin/kill").arg(browser.id().to_string()).status();
        let _ = browser.wait();

        let without = |app: &str, name: &str| {
            let here = || front().is_some_and(|w| w.app == app);
            // Safari may have another page open from before.
            let both = || { let t = d.tabs(); ["Shop", "Notes"].iter().all(|n| t.iter().any(|t| t.title.starts_with(n))) };
            check(&format!("{name}: the tabs"), wait(40, || here() && both()), format!("{:?} {:?}", d.tabs(), d.context().windows));
            // A window that has just come still moves.
            std::thread::sleep(Duration::from_secs(3));
            let (Some(w), n) = (front(), d.tabs().len()) else { return };
            let r = act(Action::FocusWindow { hwnd: w.hwnd, title: d.tabs().iter().find(|t| t.title.starts_with("Shop")).map(|t| t.title.clone()).unwrap_or_default() });
            check(&format!("{name}: go to a tab by its title"), r.as_ref().is_ok_and(|o| o.verified) && wait(5, || active(&shop)), format!("{} {:?}", show(&r), d.tabs()));
            let r = open(&notes);
            check(&format!("{name}: a site that is open gets its tab"), went(&r, "existing_tab") && active(&notes) && d.tabs().len() == n, format!("{} {:?}", show(&r), d.tabs()));
            let text = d.page_text(w.hwnd).unwrap_or_default();
            check(&format!("{name}: the whole text"), text.contains("Top of Notes") && text.contains("Bottom of Notes") && !text.contains("hunter2"), format!("{text:?}"));
            let links = d.links(w.hwnd).unwrap_or_default();
            check(&format!("{name}: the links"), links.contains(&("A far link".to_owned(), format!("{notes}far"))), format!("{links:?}"));
            let r = open(&far);
            check(&format!("{name}: the same site goes on in its tab"), went(&r, "same_tab") && active(&far) && d.tabs().len() == n, format!("{} {:?}", show(&r), d.tabs()));
            let r = keys("ctrl+w");
            // With one tab left, Safari shows none.
            check(&format!("{name}: close a tab"), r.is_ok() && wait(5, || d.tabs().len() < n), format!("{} {:?}", show(&r), d.tabs()));
            // Last, since Safari then asks whether to keep the password beside it.
            let _ = open(&notes);
            let field = || d.inspect(w.hwnd).unwrap_or_default().into_iter().find(|e| e.role == "edit" && e.name.contains("Name"));
            wait(10, || field().is_some());
            if let Some(f) = field() {
                let (x, y) = f.rect.center();
                let _ = act(Action::Click { x, y, button: MouseButton::Left, count: 1 });
                let r = act(Action::TypeText { text: "teh Skyjet, recieve it".into() });
                let text = d.page_text(w.hwnd).unwrap_or_default();
                check(&format!("{name}: words typed on a page are not corrected"), r.as_ref().is_ok_and(|o| o.verified) && text.contains("Typed teh Skyjet, recieve it"), format!("{} {text:?}", show(&r)));
            } else { check(&format!("{name}: a field"), false, String::new()); }
        };
        let mut browser = Command::new(&chromium).args(["--no-first-run", "--no-default-browser-check", "--use-mock-keychain", "--disable-sync", "--disable-extensions", &shop, &notes]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        without("chromium", "without the extension");
        let _ = Command::new("/bin/kill").arg(browser.id().to_string()).status();
        let _ = browser.wait();
        for u in [&shop, &notes] { let _ = Command::new("/usr/bin/open").args(["-a", "Safari", u]).status(); std::thread::sleep(Duration::from_secs(4)); }
        without("safari", "Safari");
        failed.load(SeqCst)
    }
}
