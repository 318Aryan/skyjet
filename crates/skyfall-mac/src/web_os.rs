//! What `web` needs of macOS: the socket, who is at its other end, the place of a page, and the files that browsers look for.
use crate::{apps, ax, screens, win};
use anyhow::{Context, Result, anyhow, bail, ensure};
use skyfall_core::Rect;
use std::{collections::HashMap, io::ErrorKind, os::unix::fs::PermissionsExt, path::{Path, PathBuf}};
use tokio::net::{UnixListener, UnixStream};

pub use win::program;
/// Browsers of Chromium, whose extensions these are.
pub const BROWSERS: &[&str] = &["chrome", "msedge", "brave", "vivaldi", "opera", "chromium", "arc"];
/// Name of the app, and where it looks for programs that an extension may start.
const HOSTS: [(&str, &str); 6] = [("Google Chrome", "Google/Chrome"), ("Microsoft Edge", "Microsoft Edge"), ("Brave Browser", "BraveSoftware/Brave-Browser"), ("Chromium", "Chromium"), ("Arc", "Arc/User Data"), ("Vivaldi", "Vivaldi")];

pub fn pid_of(hwnd: i64) -> u32 { win::drawn_as(hwnd).map_or(0, |d| d.pid as u32) }
pub fn title(hwnd: i64) -> String { win::open(hwnd).ok().and_then(|w| w.text("AXTitle")).unwrap_or_default() }
pub fn exe_of(pid: u32) -> Option<String> { Some(win::app_of(pid as i32)).filter(|a| !a.is_empty()) }
pub fn show(browser: &str) -> Result<()> { apps::tool("/usr/bin/open", &["-a", if browser == "msedge" { "Microsoft Edge" } else { "Google Chrome" }]).map(|_| ()) }

fn info(pid: u32) -> Option<libc::proc_bsdinfo> {
    let (mut i, size) = (unsafe { std::mem::zeroed::<libc::proc_bsdinfo>() }, size_of::<libc::proc_bsdinfo>() as i32);
    (unsafe { libc::proc_pidinfo(pid as i32, libc::PROC_PIDTBSDINFO, 0, (&raw mut i).cast(), size) } == size).then_some(i)
}
pub fn user_of(pid: u32) -> Option<String> { Some(info(pid)?.pbi_uid.to_string()) }
/// Who started this process, and who started that one.
pub fn parents(pid: u32) -> Option<HashMap<u32, u32>> {
    let mut p = pid;
    Some((0..3).map_while(|_| { let of = p; p = info(of)?.pbi_ppid; Some((of, p)) }).collect())
}

/// The part of a browser window that shows the page, and how many of Skyjet's pixels one of the page takes. None if the window shows another
/// page, such as a private one, of which the extension is not told.
pub fn view(hwnd: i64, url: &str, (w, h): (f64, f64), dpr: f64) -> Option<(Rect, f64)> {
    let page = ax::page(&win::open(hwnd).ok()?)?;
    let bare = |a: &str| a.split('#').next().unwrap_or_default().to_owned();
    if bare(&page.text("AXURL")?) != bare(url) { return None; }
    let r = page.frame().map(ax::to_rect)?;
    let (x, y) = r.center();
    let screen = screens().into_iter().find(|m| m.rect.contains(x, y))?;
    let scale = dpr * crate::scale() / f64::from(screen.scale);
    let near = |a: i32, b: f64| (f64::from(a) - b * scale).abs() <= 20.0 * scale;
    // A page does not count a scroll bar as part of itself in every browser.
    (near(r.w, w) && near(r.h, h)).then_some((r, scale))
}

/// In a folder that macOS keeps for this account alone. The one for temporary files is emptied now and then.
pub fn pipe(id: u64) -> Result<String> {
    let mut buf = [0u8; 1024];
    let n = unsafe { libc::confstr(libc::_CS_DARWIN_USER_CACHE_DIR, buf.as_mut_ptr().cast(), buf.len()) };
    ensure!(n > 1 && n <= buf.len(), "macOS has no folder for this account");
    Ok(format!("{}skyfall-browser-{id:016x}", std::str::from_utf8(&buf[..n - 1])?))
}
/// A socket that only this account can open. It stays as a file when its program ends, and is then replaced.
pub fn listen(name: &str, _first: bool) -> Result<UnixListener> {
    ensure!(std::os::unix::net::UnixStream::connect(name).is_err(), "another Skyjet listens already");
    match std::fs::remove_file(name) { Err(e) if e.kind() != ErrorKind::NotFound => bail!(e), _ => {} }
    let l = UnixListener::bind(name)?;
    private(Path::new(name))?;
    Ok(l)
}
fn private(file: &Path) -> Result<()> { Ok(std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600))?) }
fn known(s: UnixStream) -> Option<(UnixStream, u32)> { let pid = s.peer_cred().ok()?.pid()?; Some((s, pid as u32)) }
/// The next program that connects, and its number.
pub async fn accept(server: &mut UnixListener, _name: &str) -> Option<(UnixStream, u32)> {
    match server.accept().await { Ok((s, _)) => known(s), Err(e) => { tracing::warn!("browser: {e}"); tokio::time::sleep(std::time::Duration::from_secs(1)).await; None } }
}
/// The program that listens, and its number. None while there is none.
pub async fn connect(name: &str) -> Result<Option<(UnixStream, u32)>> { Ok(UnixStream::connect(name).await.ok().and_then(known)) }

fn support() -> Result<PathBuf> { Ok(PathBuf::from(std::env::var_os("HOME").context("no home folder")?).join("Library/Application Support")) }
fn entry(folder: &Path) -> PathBuf { folder.join("NativeMessagingHosts").join(format!("{}.json", crate::web::HOST)) }

/// Gives each browser on this Mac its copy of the description of the host.
pub fn register(file: &Path) -> Result<()> { register_in(&support()?, Path::new("/Applications"), &std::fs::read(file)?) }
fn register_in(support: &Path, apps: &Path, host: &[u8]) -> Result<()> {
    // macOS runs an app that was never moved after its download from a place that changes with every start.
    ensure!(!String::from_utf8_lossy(host).contains("/AppTranslocation/"), "move Skyjet into the Applications folder and open it from there first");
    for (app, folder) in HOSTS {
        let folder = support.join(folder);
        if !folder.exists() && !apps.join(format!("{app}.app")).exists() { continue; }
        let to = entry(&folder);
        std::fs::create_dir_all(to.parent().ok_or_else(|| anyhow!("no folder"))?)?;
        std::fs::write(&to, host)?;
        private(&to)?;
    }
    Ok(())
}
pub fn unregister() -> Result<()> { unregister_in(&support()?) }
fn unregister_in(support: &Path) -> Result<()> {
    for (_, folder) in HOSTS { match std::fs::remove_file(entry(&support.join(folder))) { Err(e) if e.kind() != ErrorKind::NotFound => bail!(e), _ => {} } }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_browser_there_is_gets_a_private_copy_and_loses_it_again() {
        let d = std::env::temp_dir().join(format!("skyjet-hosts-{}", std::process::id()));
        let apps = d.join("apps");
        std::fs::create_dir_all(d.join("Arc/User Data")).unwrap();
        std::fs::create_dir_all(apps.join("Chromium.app")).unwrap();
        assert!(register_in(&d, &apps, b"/private/var/folders/a/AppTranslocation/b/Skyjet.app").is_err());
        register_in(&d, &apps, b"{}").unwrap();
        for (_, f) in HOSTS { assert_eq!(entry(&d.join(f)).exists(), ["Arc/User Data", "Chromium"].contains(&f), "{f}"); }
        assert_eq!(std::fs::metadata(entry(&d.join("Chromium"))).unwrap().permissions().mode() & 0o777, 0o600);
        unregister_in(&d).unwrap();
        unregister_in(&d).unwrap();
        assert!(!entry(&d.join("Chromium")).exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
