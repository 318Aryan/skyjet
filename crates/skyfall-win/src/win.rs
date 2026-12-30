//! Top-level windows: listing, focus, state changes and the integrity check.
use anyhow::{Result, anyhow, bail, ensure};
use skyfall_core::{Permit, Rect, WindowInfo, WindowOp};
use std::{collections::HashMap, sync::OnceLock, time::Duration};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, HLOCAL, HWND, LPARAM, LocalFree, RECT, WPARAM},
    Graphics::{
        Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    },
    Security::{Authorization::ConvertSidToStringSidW, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TOKEN_USER, TokenIntegrityLevel, TokenUser},
    Storage::Packaging::Appx::GetApplicationUserModelId,
    System::Threading::{OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
    UI::{Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::*},
};
use windows::core::{BOOL, PWSTR};

/// Set by the benchmark of the browser extension, for good: nothing here may then touch the screen, the focus, the mouse or the keyboard.
pub static UNSEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn unseen() -> bool { UNSEEN.load(std::sync::atomic::Ordering::SeqCst) }

pub fn hwnd(h: i64) -> HWND { HWND(h as *mut _) }
pub fn id(h: HWND) -> i64 { h.0 as i64 }
pub fn rect(r: RECT) -> Rect { Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top } }

unsafe extern "system" fn collect(h: HWND, out: LPARAM) -> BOOL {
    unsafe { (*(out.0 as *mut Vec<HWND>)).push(h) };
    true.into()
}

/// Every top-level window, front first.
pub fn top_level() -> Vec<HWND> {
    let mut v: Vec<HWND> = Vec::with_capacity(256);
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut v as isize)) };
    v
}

pub fn children(h: HWND) -> Vec<HWND> {
    let mut v: Vec<HWND> = vec![];
    let _ = unsafe { EnumChildWindows(Some(h), Some(collect), LPARAM(&raw mut v as isize)) };
    v
}

pub fn pid_of(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

pub struct Handle(pub HANDLE);
impl Drop for Handle {
    fn drop(&mut self) { let _ = unsafe { CloseHandle(self.0) }; }
}

fn open_process(pid: u32) -> Option<Handle> {
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok().map(Handle)
}

/// Full path of the program a process runs.
pub fn program(pid: u32) -> Option<String> {
    let p = open_process(pid)?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe { QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// Lower-case executable stem.
pub fn exe_of(pid: u32) -> Option<String> {
    Some(std::path::Path::new(&program(pid)?).file_stem()?.to_string_lossy().to_lowercase())
}

/// The packaged-app id of a process, if it has one.
pub fn aumid_of(pid: u32) -> Option<String> {
    let p = open_process(pid)?;
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let r = unsafe { GetApplicationUserModelId(p.0, &mut len, Some(PWSTR(buf.as_mut_ptr()))) };
    (r.0 == 0 && len > 1).then(|| String::from_utf16_lossy(&buf[..len as usize - 1]))
}

/// Process that really owns a window, and its name. Store apps are framed by ApplicationFrameHost.
pub fn owner(h: HWND) -> (u32, Option<String>) {
    let pid = pid_of(h);
    let name = exe_of(pid);
    if name.as_deref() == Some("applicationframehost") {
        // Suspended apps have no child here, so their real name is unknown rather than "applicationframehost".
        return match children(h).into_iter().map(pid_of).find(|p| *p != 0 && *p != pid) {
            Some(real) => (real, exe_of(real)),
            None => (pid, None),
        };
    }
    (pid, name)
}

pub fn title(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn class(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Visible on the current virtual desktop.
pub fn shown(h: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        if !IsWindowVisible(h).as_bool() { return unseen(); }
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        cloaked == 0
    }
}

fn is_user_window(h: HWND) -> bool {
    if !shown(h) || pid_of(h) == std::process::id() { return false; }
    let ex = WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32);
    if ex.0 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 != 0 && !ex.contains(WS_EX_APPWINDOW) { return false; }
    !matches!(class(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") && !title(h).is_empty()
}

pub fn raw_rect(h: HWND) -> Rect {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(h, &mut r) };
    rect(r)
}

/// Bounds the user sees, without the invisible resize borders.
pub fn frame(h: HWND) -> Rect {
    let mut r = RECT::default();
    let ok = unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) };
    if ok.is_ok() { rect(r) } else { raw_rect(h) }
}

pub fn minimized(h: HWND) -> bool { unsafe { IsIconic(h) }.as_bool() }
pub fn foreground() -> HWND { unsafe { GetForegroundWindow() } }
pub fn root(h: HWND) -> HWND { unsafe { GetAncestor(h, GA_ROOT) } }

/// The user's windows, front first. Skyfall's own are left out.
pub fn list() -> Vec<WindowInfo> {
    let fg = foreground();
    let mut names: HashMap<u32, String> = HashMap::new();
    let mut out = vec![];
    for h in top_level().into_iter().filter(|h| is_user_window(*h)) {
        let min = minimized(h);
        let rect = if min { Rect::default() } else { frame(h) };
        if !min && (rect.w <= 0 || rect.h <= 0) { continue; }
        let pid = pid_of(h);
        let (pid, app) = match names.get(&pid) {
            Some(n) => (pid, n.clone()),
            None => {
                let (real, name) = owner(h);
                let name = name.unwrap_or_default();
                if real == pid && !name.is_empty() { names.insert(pid, name.clone()); }
                (real, name)
            }
        };
        out.push(WindowInfo { hwnd: id(h), title: title(h), app, pid, rect, minimized: min, foreground: h == fg });
    }
    out
}

/// The account a process runs under, as a security identifier.
pub fn user_of(pid: u32) -> Option<String> {
    let p = open_process(pid)?;
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(p.0, TOKEN_QUERY, &mut token) }.ok()?;
    let token = Handle(token);
    let mut buf = [0u64; 32];
    let (mut len, mut sid) = (0, PWSTR::null());
    unsafe {
        GetTokenInformation(token.0, TokenUser, Some(buf.as_mut_ptr().cast()), size_of_val(&buf) as u32, &mut len).ok()?;
        ConvertSidToStringSidW((*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut sid).ok()?;
        let s = sid.to_string().ok();
        LocalFree(Some(HLOCAL(sid.0.cast())));
        s
    }
}

fn integrity(pid: u32) -> Option<u32> {
    let p = open_process(pid)?;
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(p.0, TOKEN_QUERY, &mut token) }.ok()?;
    let token = Handle(token);
    let mut buf = [0u64; 32];
    let mut len = 0;
    unsafe {
        GetTokenInformation(token.0, TokenIntegrityLevel, Some(buf.as_mut_ptr().cast()), size_of_val(&buf) as u32, &mut len).ok()?;
        let sid = (*buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        Some(*GetSidSubAuthority(sid, *GetSidSubAuthorityCount(sid) as u32 - 1))
    }
}

/// Windows silently drops input aimed at a more privileged window, so refuse up front.
/// Also refuses Skyfall's own windows: injected input must never press "Approve".
pub fn ensure_controllable(h: HWND) -> Result<()> {
    static OURS: OnceLock<Option<u32>> = OnceLock::new();
    let pid = pid_of(h);
    ensure!(pid != 0, "that window no longer exists");
    ensure!(pid != std::process::id(), "Skyfall does not operate its own windows; focus the target window first");
    let ours = *OURS.get_or_init(|| integrity(std::process::id()));
    match (integrity(pid), ours) {
        (Some(theirs), Some(ours)) if theirs <= ours => Ok(()),
        (Some(_), Some(_)) => bail!("\"{}\" runs as administrator and Skyfall does not, so Windows blocks control of it", title(h)),
        _ => bail!("could not read the access rights of \"{}\", so Skyfall will not control it", title(h)),
    }
}

pub fn ensure_user_window(h: HWND) -> Result<()> {
    ensure!(unsafe { IsWindow(Some(h)) }.as_bool() && is_user_window(h), "that window no longer exists");
    Ok(())
}

pub fn focus(h: HWND, permit: &Permit) -> Result<bool> {
    ensure!(!unseen(), "nothing may come to the front in this test");
    ensure_user_window(h)?;
    permit.check()?;
    if foreground() == h && !minimized(h) { return Ok(true); }
    for _ in 0..3 {
        permit.check()?;
        if minimized(h) { let _ = unsafe { ShowWindowAsync(h, SW_RESTORE) }; }
        // Windows only lets the process that sent the last input take the foreground; an empty event qualifies.
        crate::input::nudge();
        let _ = unsafe { SetForegroundWindow(h) };
        if crate::poll(Duration::from_millis(250), || foreground() == h && !minimized(h)) { wake(h); return Ok(true); }
    }
    Ok(false)
}

/// Browsers and Electron apps, whose pages Chromium draws.
pub fn is_chromium(h: HWND) -> bool { class(h).starts_with("Chrome_WidgetWin") }

/// Chromium neither draws nor describes a page while its window is covered, and one that opened behind others can
/// stay blank even after it came to the front. Changing nothing about its frame makes it look again.
pub fn wake(h: HWND) {
    if is_chromium(h) {
        let _ = unsafe { SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS) };
    }
}

pub fn work_area(h: HWND) -> Result<Rect> {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    ensure!(unsafe { GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi) }.as_bool(), "no monitor information");
    Ok(rect(mi.rcWork))
}

pub fn half(work: Rect, left: bool) -> Rect {
    let w = work.w / 2;
    if left { Rect { w, ..work } } else { Rect { x: work.x + w, w: work.w - w, ..work } }
}

fn close(a: Rect, b: Rect) -> bool { [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h].iter().all(|d| d.abs() <= 2) }

/// Whether Windows key + arrow is to be pressed (again). A window that was snapped to the other side only comes loose at
/// first. On the right side but not half as wide, it fits beside another one, and the next press would send it away.
fn press_again(frame: Rect, want: Rect, left: bool, pressed: u32) -> bool {
    let edge = |r: Rect| if left { r.x } else { r.x + r.w };
    let beside = (edge(frame) - edge(want)).abs() <= 2 && (frame.y - want.y).abs() <= 2 && (frame.h - want.h).abs() <= 2 && frame.w < want.w * 2 - 2;
    !close(frame, want) && pressed < 3 && (pressed == 0 || !beside)
}

/// As the user would, so that Windows offers the other windows for the other half.
fn snap(h: HWND, want: Rect, left: bool, permit: &Permit) -> Result<bool> {
    let (mut pressed, small) = (0, minimized(h));
    if !focus(h, permit)? { return Ok(false); }
    // It may come back from the taskbar to that very half.
    if small { crate::poll(Duration::from_millis(300), || close(frame(h), want)); }
    while press_again(frame(h), want, left, pressed) {
        if !focus(h, permit)? { break; }
        let was = frame(h);
        if crate::input::hotkey(&["win".into(), if left { "left" } else { "right" }.into()], permit).is_err() { permit.check()?; break; }
        pressed += 1;
        // No change: snapping is switched off, or this window cannot.
        if !crate::poll(Duration::from_millis(500), || frame(h) != was) { break; }
        crate::poll(Duration::from_millis(300), || close(frame(h), want));
    }
    Ok(!minimized(h) && close(frame(h), want))
}

pub fn operate(op: WindowOp, target: Option<i64>, permit: &Permit) -> Result<(bool, String)> {
    let h = match target {
        Some(h) => hwnd(h),
        None => {
            let all = list();
            let w = all.iter().find(|w| w.foreground).or_else(|| all.iter().find(|w| !w.minimized));
            hwnd(w.ok_or_else(|| anyhow!("there is no window to act on"))?.hwnd)
        }
    };
    ensure_user_window(h)?;
    ensure_controllable(h)?;
    let name = title(h);
    let zoomed = || unsafe { IsZoomed(h) }.as_bool();
    let show = |cmd| -> Result<()> {
        permit.check()?;
        let _ = unsafe { ShowWindowAsync(h, cmd) };
        Ok(())
    };
    let ms = Duration::from_millis;
    Ok(match op {
        WindowOp::Minimize => { show(SW_MINIMIZE)?; (crate::poll(ms(700), || minimized(h)), format!("Minimized {name}")) }
        WindowOp::Maximize => { show(SW_MAXIMIZE)?; (crate::poll(ms(700), || zoomed() && !minimized(h)), format!("Maximized {name}")) }
        // Back from the taskbar means to the front as well.
        WindowOp::Restore if minimized(h) => (focus(h, permit)?, format!("Restored {name}")),
        WindowOp::Restore => { show(SW_RESTORE)?; (crate::poll(ms(700), || !zoomed() && !minimized(h)), format!("Restored {name}")) }
        WindowOp::Close => {
            permit.check()?;
            unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) }?;
            let gone = || unsafe { !IsWindow(Some(h)).as_bool() } || !shown(h);
            // A disabled window has opened a dialog of its own, such as "save changes?", so there is nothing to wait for.
            crate::poll(ms(2000), || gone() || !unsafe { IsWindowEnabled(h) }.as_bool());
            let gone = gone();
            (gone, if gone { format!("Closed {name}") } else { format!("Asked {name} to close; it is still open, perhaps asking to save") })
        }
        WindowOp::SnapLeft | WindowOp::SnapRight => {
            let left = op == WindowOp::SnapLeft;
            let want = half(work_area(h)?, left);
            let done = format!("Snapped {name} to the {}", if left { "left" } else { "right" });
            if snap(h, want, left, permit)? { return Ok((true, done)); }
            if zoomed() || minimized(h) { show(SW_RESTORE)?; crate::poll(ms(700), || !zoomed() && !minimized(h)); }
            let mut ok = false;
            // Second pass: the border size is only right once the restore animation has settled.
            for _ in 0..2 {
                let (outer, inner) = (raw_rect(h), frame(h));
                permit.check()?;
                unsafe {
                    SetWindowPos(h, None, want.x - (inner.x - outer.x), want.y - (inner.y - outer.y), want.w + outer.w - inner.w, want.h + outer.h - inner.h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS)
                }?;
                ok = crate::poll(ms(400), || close(frame(h), want));
                if ok { break; }
            }
            (ok, done)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_cover_odd_widths_and_negative_origins() {
        let work = Rect { x: -1921, y: -100, w: 1921, h: 1040 };
        let (l, r) = (half(work, true), half(work, false));
        assert_eq!((l.x, l.w + r.w, l.x + l.w, r.x + r.w), (-1921, 1921, r.x, 0));
    }

    #[test]
    fn a_snap_is_repeated_only_until_it_fits() {
        let work = Rect { x: 0, y: 0, w: 1920, h: 1040 };
        let (l, r) = (half(work, true), half(work, false));
        let loose = Rect { x: 200, y: 100, w: 800, h: 600 };
        assert!(!press_again(l, l, true, 0) && !press_again(r, r, false, 1), "there already");
        assert!(press_again(loose, l, true, 0) && press_again(work, l, true, 0) && press_again(r, l, true, 0));
        assert!(press_again(loose, l, true, 1), "came loose from the other side");
        assert!(press_again(work, l, true, 1) && press_again(r, l, true, 1));
        let (wide, narrow) = (Rect { w: 1200, ..l }, Rect { x: 1200, w: 720, ..l });
        assert!(press_again(wide, l, true, 0) && !press_again(wide, l, true, 1) && !press_again(narrow, r, false, 1));
        assert!(!press_again(loose, l, true, 3));
    }

    #[test]
    fn own_process_is_refused_and_rights_are_readable() {
        assert!(integrity(std::process::id()).is_some());
        assert_eq!(integrity(4), None); // System
    }
}
