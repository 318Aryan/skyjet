//! What `web` needs of Windows: the pipe, who is at its other end, the place of a page, and the entry that browsers look for.
use crate::{apps, win};
use anyhow::{Context, Result, ensure};
use skyfall_core::{Gate, Rect};
use std::{collections::HashMap, os::windows::io::AsRawHandle, path::Path, time::Duration};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions};
use windows::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, HANDLE, HLOCAL, LocalFree},
    Security::{Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1}, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES},
    System::{Diagnostics::ToolHelp::*, Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId}, Registry::*},
};
use windows::core::HSTRING;

pub use win::{exe_of, program, user_of};
/// Browsers of Chromium, whose extensions these are.
pub const BROWSERS: &[&str] = &["chrome", "msedge", "brave", "vivaldi", "opera", "chromium"];
/// Edge, Brave and Vivaldi look here as well.
const KEY: &str = r"Software\Google\Chrome\NativeMessagingHosts\app.skyfall.browser";

pub fn pid_of(hwnd: i64) -> u32 { win::pid_of(win::hwnd(hwnd)) }
pub fn title(hwnd: i64) -> String { win::title(win::hwnd(hwnd)) }
pub fn show(browser: &str) -> Result<()> { apps::shell_open(&format!("{browser}.exe"), &Gate::new().permit()).recv()? }

/// The part of a browser window that shows the page, and how many pixels of the screen one of the page takes.
pub fn view(hwnd: i64, _url: &str, (w, h): (f64, f64), dpr: f64) -> Option<(Rect, f64)> {
    let (w, h) = (w * dpr, h * dpr);
    win::children(win::hwnd(hwnd)).into_iter().filter(|c| win::class(*c) == "Chrome_RenderWidgetHostHWND" && win::shown(*c)).map(win::raw_rect)
        .find(|r| (f64::from(r.w) - w).abs() <= 2.0 && (f64::from(r.h) - h).abs() <= 2.0).map(|r| (r, dpr))
}

/// Who started each process.
pub fn parents(_pid: u32) -> Option<HashMap<u32, u32>> {
    let mut parents = HashMap::new();
    unsafe {
        let all = win::Handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(all.0, &mut e);
        while more.is_ok() { parents.insert(e.th32ProcessID, e.th32ParentProcessID); more = Process32NextW(all.0, &mut e); }
    }
    Some(parents)
}

pub fn pipe(id: u64) -> Result<String> { Ok(format!(r"\\.\pipe\skyfall-browser-{id:016x}")) }

/// A pipe that only this account can open, and only on this PC.
pub fn listen(name: &str, first: bool) -> Result<NamedPipeServer> {
    let sddl = HSTRING::from(format!("D:P(A;;GA;;;{})", win::user_of(std::process::id()).context("no account")?));
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut sd, None)?;
        let mut a = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
        let r = ServerOptions::new().first_pipe_instance(first).reject_remote_clients(true).create_with_security_attributes_raw(name, (&raw mut a).cast());
        LocalFree(Some(HLOCAL(sd.0)));
        Ok(r?)
    }
}
/// The next program that connects, and its number.
pub async fn accept(server: &mut NamedPipeServer, name: &str) -> Option<(NamedPipeServer, u32)> {
    let ok = server.connect().await.is_ok();
    let next = loop { match listen(name, false) { Ok(s) => break s, Err(e) => { tracing::warn!("browser: {e:#}"); tokio::time::sleep(Duration::from_secs(1)).await } } };
    let (pipe, mut pid) = (std::mem::replace(server, next), 0);
    (ok && unsafe { GetNamedPipeClientProcessId(HANDLE(pipe.as_raw_handle()), &mut pid) }.is_ok()).then_some((pipe, pid))
}
/// The program that listens, and its number. None while there is none.
pub async fn connect(name: &str) -> Result<Option<(NamedPipeClient, u32)>> {
    let Ok(p) = ClientOptions::new().open(name) else { return Ok(None) };
    let mut pid = 0;
    unsafe { GetNamedPipeServerProcessId(HANDLE(p.as_raw_handle()), &mut pid) }?;
    Ok(Some((p, pid)))
}

/// Tells browsers where the description of the host is.
pub fn register(file: &Path) -> Result<()> {
    let path = HSTRING::from(file.as_os_str());
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(KEY), None, REG_SZ.0, Some(path.as_ptr().cast()), (path.len() as u32 + 1) * 2) }.ok()?;
    Ok(())
}
pub fn unregister() -> Result<()> {
    let r = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(KEY)) };
    ensure!(r.is_ok() || r == ERROR_FILE_NOT_FOUND, "Windows did not remove the entry: {}", r.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn browsers_look_for_the_name_that_the_extension_uses() { assert!(super::KEY.ends_with(crate::web::HOST)); }
}
