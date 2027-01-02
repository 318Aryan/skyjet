//! What the app itself needs from macOS, in place of the Windows calls beside it.
#![allow(non_snake_case, clippy::upper_case_acronyms)] // `SYSTEMTIME` and `GetLocalTime` stand in for the Windows ones.
use anyhow::{Result, ensure};
use std::{ffi::CString, os::unix::{ffi::OsStrExt, process::CommandExt}, path::{Path, PathBuf}, process::Command, sync::atomic::{AtomicI32, Ordering::SeqCst}};

/// A program by its name. An app started from the Finder gets a short PATH, so the places of the usual installers are added.
pub fn program(name: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/bin"));
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).chain(home).chain(["/opt/homebrew/bin", "/usr/local/bin"].map(Into::into)).map(|d| d.join(name)).find(|p| p.is_file())
}

pub fn free_space(dir: &Path) -> Result<u64> {
    let (path, mut s) = (CString::new(dir.as_os_str().as_bytes())?, unsafe { std::mem::zeroed::<libc::statfs>() });
    ensure!(unsafe { libc::statfs(path.as_ptr(), &mut s) } == 0, "the free disk space could not be read: {}", std::io::Error::last_os_error());
    Ok(s.f_bavail * u64::from(s.f_bsize))
}

// ---- the leash on provider processes -------------------------------------------------------------------------

/// The leaders of the groups under the emergency stop, 0 where free. No lock, so that the stop thread can always read it.
static GROUPS: [AtomicI32; 64] = [const { AtomicI32::new(0) }; 64];

/// A group of its own takes along whatever the program starts.
pub fn own_group(c: &mut Command) { c.process_group(0); }

/// Ours to end: a child of this process, or what is left of a group whose leader is gone. Numbers of processes are used again.
fn ours(leader: i32) -> bool {
    let mut i = unsafe { std::mem::zeroed::<libc::proc_bsdinfo>() };
    let size = size_of_val(&i) as i32;
    let known = unsafe { libc::proc_pidinfo(leader, libc::PROC_PIDTBSDINFO, 0, (&raw mut i).cast(), size) } == size;
    !known || i.pbi_ppid == std::process::id()
}
/// False if the process is not the leader of its group, or there is no room.
pub fn leash(pid: u32) -> bool {
    let pid = pid as i32;
    if unsafe { libc::getpgid(pid) } != pid { return false; }
    GROUPS.iter().any(|g| {
        let old = g.load(SeqCst);
        // 0 asks only whether any of that group is left.
        (old == 0 || unsafe { libc::kill(-old, 0) } != 0) && g.compare_exchange(old, pid, SeqCst, SeqCst).is_ok()
    })
}
pub fn kill_all() {
    for g in &GROUPS {
        let leader = g.swap(0, SeqCst);
        if leader > 0 && ours(leader) { unsafe { libc::kill(-leader, libc::SIGKILL) }; }
    }
}

// ---- time ----------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct SYSTEMTIME { pub wYear: u16, pub wMonth: u16, pub wDayOfWeek: u16, pub wDay: u16, pub wHour: u16, pub wMinute: u16, pub wSecond: u16 }

/// # Safety
/// Always safe. It is marked like the Windows call it stands in for.
pub unsafe fn GetLocalTime() -> SYSTEMTIME {
    let mut t = unsafe { std::mem::zeroed::<libc::tm>() };
    unsafe { let now = libc::time(std::ptr::null_mut()); libc::localtime_r(&now, &mut t); }
    SYSTEMTIME { wYear: (t.tm_year + 1900) as u16, wMonth: (t.tm_mon + 1) as u16, wDayOfWeek: t.tm_wday as u16, wDay: t.tm_mday as u16, wHour: t.tm_hour as u16, wMinute: t.tm_min as u16, wSecond: t.tm_sec as u16 }
}

/// Minutes that this Mac's clock is ahead of UTC at a local time, with summer time as it is then.
pub fn ahead(t: &SYSTEMTIME) -> Result<i64> {
    let mut m = unsafe { std::mem::zeroed::<libc::tm>() };
    (m.tm_year, m.tm_mon, m.tm_mday, m.tm_hour, m.tm_min, m.tm_sec, m.tm_isdst) = (i32::from(t.wYear) - 1900, i32::from(t.wMonth) - 1, t.wDay.into(), t.wHour.into(), t.wMinute.into(), t.wSecond.into(), -1);
    // `mktime` turns 30 February into a day in March instead of refusing it.
    ensure!((1..=12).contains(&t.wMonth) && t.wHour < 24 && t.wMinute < 60 && t.wSecond < 60, "no such time");
    ensure!(unsafe { libc::mktime(&mut m) } != -1 && m.tm_mday == i32::from(t.wDay), "no such day");
    Ok(m.tm_gmtoff / 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn the_stop_ends_a_program_and_all_it_started() {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "sleep 60 & sleep 60"]);
        own_group(&mut c);
        let mut child = c.spawn().unwrap();
        let group = child.id() as i32;
        assert!(leash(child.id()));
        kill_all();
        assert!(!child.wait().unwrap().success());
        let begun = Instant::now();
        while unsafe { libc::kill(-group, 0) } == 0 { assert!(begun.elapsed() < Duration::from_secs(5), "something it started is still running"); std::thread::sleep(Duration::from_millis(10)); }
        // One that shares Skyjet's own group must never be taken, or the stop would end Skyjet.
        let mut same = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        assert!(!leash(same.id()));
        same.kill().unwrap();
        same.wait().unwrap();
    }
    #[test]
    fn days_that_do_not_exist_are_refused() {
        let t = SYSTEMTIME { wYear: 2026, wMonth: 2, wDay: 28, wHour: 12, ..Default::default() };
        assert!(ahead(&t).is_ok());
        assert!(ahead(&SYSTEMTIME { wDay: 30, ..t }).is_err() && ahead(&SYSTEMTIME { wMonth: 13, ..t }).is_err() && ahead(&SYSTEMTIME { wHour: 24, ..t }).is_err());
    }
    #[test]
    fn there_is_some_space() { assert!(free_space(&std::env::temp_dir()).unwrap() > 1 << 20); }
}
