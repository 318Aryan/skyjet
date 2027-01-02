//! Files and folders: searched through Spotlight, deleted into the Trash, and never written over one another.
use crate::{find, office};
use anyhow::{Context, Result, anyhow, bail, ensure};
use objc2_foundation::{NSFileManager, NSString, NSURL};
use skyfall_core::{Permit, clean_path as clean};
use std::{ffi::{CString, c_char, c_int, c_void}, io::{BufRead, BufReader, ErrorKind}, os::unix::{ffi::OsStrExt, fs::MetadataExt}, path::{Path, PathBuf}, process::{Command, Stdio}, sync::mpsc::Sender};

fn home() -> PathBuf { std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default() }

/// Unlike `Path::exists`, true for broken links as well. Where macOS does not let Skyjet look, that is the answer.
fn exists(p: &Path) -> Result<bool> {
    match p.symlink_metadata() { Ok(_) => Ok(true), Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(false), Err(e) => Err(plain(e, p)) }
}

/// The error in words that say what to do about it.
fn plain(e: std::io::Error, p: &Path) -> anyhow::Error {
    if e.raw_os_error() == Some(libc::EPERM) || e.kind() == ErrorKind::PermissionDenied {
        let place = ["Desktop", "Documents", "Downloads"].into_iter().find(|f| p.starts_with(home().join(f)));
        return match place {
            Some(f) => anyhow!("macOS does not let Skyjet use your {f} folder. Allow it in System Settings, Privacy & Security, Files & Folders, Skyjet, and try again"),
            None => anyhow!("macOS does not let Skyjet change or read {}", p.display()),
        };
    }
    match e.kind() {
        ErrorKind::AlreadyExists => anyhow!("{} already exists", p.display()),
        ErrorKind::StorageFull => anyhow!("the disk is full"),
        _ => anyhow!("macOS could not do it with {}: {e}", p.display()),
    }
}

/// Losing one of these would wreck the Mac or the user's account.
fn ensure_expendable(p: &Path) -> Result<()> {
    // The real place, whatever link leads there.
    let low = |p: &Path| PathBuf::from(p.canonicalize().unwrap_or_else(|_| p.into()).to_string_lossy().to_lowercase());
    let (mine, home) = (low(p), home());
    let no = || anyhow!("Skyjet will not move or delete {}", p.display());
    let keep = ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Movies", "Library", "Applications"].map(|f| home.join(f)).into_iter().chain(["/Applications", "/Library", "/Users", "/Volumes", "/opt", "/private/tmp", "/private/var"].map(PathBuf::from)).chain([home.clone()]);
    for k in keep { ensure!(!low(&k).starts_with(&mine), no()); }
    for own in ["/system", "/usr", "/bin", "/sbin", "/dev", "/cores", "/private/etc", "/private/var/db", "/library/apple"] { ensure!(!mine.starts_with(own), "Skyjet will not move or delete what belongs to macOS"); }
    // A disk shows up as a folder on another device than the one around it.
    if let (Ok(a), Some(Ok(b))) = (p.symlink_metadata(), p.parent().map(Path::symlink_metadata)) { ensure!(a.is_symlink() || b.is_symlink() || a.dev() == b.dev(), "Skyjet will not move or delete a whole disk"); }
    Ok(())
}

fn c(p: &Path) -> Result<CString> { CString::new(p.as_os_str().as_bytes()).with_context(|| format!("{} is not a file name", p.display())) }

/// Moves within one disk. What is already there stays, also when it appeared a moment ago.
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let (a, b) = (c(from).map_err(std::io::Error::other)?, c(to).map_err(std::io::Error::other)?);
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

// copyfile.h. It keeps dates, tags and permissions, and shares the blocks where the disk can.
unsafe extern "C" {
    fn copyfile_state_alloc() -> *mut c_void;
    fn copyfile_state_free(state: *mut c_void) -> c_int;
    fn copyfile_state_set(state: *mut c_void, flag: u32, value: *const c_void) -> c_int;
    fn copyfile(from: *const c_char, to: *const c_char, state: *mut c_void, flags: u32) -> c_int;
}
const ALL: u32 = 0b1111;
const RECURSIVE: u32 = 1 << 15;
const NOFOLLOW: u32 = 1 << 18 | 1 << 19;
const CLONE: u32 = 1 << 24;
const STATUS_CB: u32 = 6;
const STATUS_CTX: u32 = 7;
const QUIT: c_int = 2;
/// Comes before and after every item, and again and again within a big file.
unsafe extern "C" fn on_copy(_: c_int, _: c_int, _: *mut c_void, _: *const c_char, _: *const c_char, permit: *mut c_void) -> c_int {
    if unsafe { &*permit.cast::<Permit>() }.cancelled() { QUIT } else { 0 }
}

/// Written under a name of its own first, so that nothing half done is left and nothing gets replaced.
fn copy(from: &Path, to: &Path, permit: &Permit) -> Result<()> {
    let (dir, name) = (to.parent().context("no folder")?, to.file_name().context("no name")?);
    let part = dir.join(format!(".{}.skyjet-{}", name.to_string_lossy().chars().take(60).collect::<String>(), std::process::id()));
    ensure!(!exists(&part)?, "{} already exists", part.display());
    let (a, b) = (c(from)?, c(&part)?);
    let done = unsafe {
        let state = copyfile_state_alloc();
        copyfile_state_set(state, STATUS_CB, on_copy as *const c_void);
        copyfile_state_set(state, STATUS_CTX, std::ptr::from_ref(permit).cast());
        let r = copyfile(a.as_ptr(), b.as_ptr(), state, ALL | RECURSIVE | NOFOLLOW | CLONE);
        let e = std::io::Error::last_os_error();
        copyfile_state_free(state);
        if r == 0 { Ok(()) } else { Err(e) }
    }.map_err(|e| plain(e, from));
    let r = permit.check().map_err(Into::into).and(done).and_then(|()| rename(&part, to).map_err(|e| plain(e, to)));
    if r.is_err() && let Ok(m) = part.symlink_metadata() { let _ = if m.is_dir() { std::fs::remove_dir_all(&part) } else { std::fs::remove_file(&part) }; }
    r
}

/// Deletes for good, and asks before every single item.
fn wipe(p: &Path, permit: &Permit) -> Result<()> {
    let bad = |e| plain(e, p);
    if p.symlink_metadata().map_err(bad)?.is_dir() {
        for e in std::fs::read_dir(p).map_err(bad)? { wipe(&e.map_err(bad)?.path(), permit)?; }
        permit.check()?;
        return std::fs::remove_dir(p).map_err(bad);
    }
    permit.check()?;
    std::fs::remove_file(p).map_err(bad)
}

fn ensure_folder(p: &Path) -> Result<()> {
    let dir = p.parent().ok_or_else(|| anyhow!("{} is not a valid destination", p.display()))?;
    ensure!(exists(dir)? && dir.is_dir(), "the folder {} does not exist", dir.display());
    Ok(())
}

pub fn create_folder(path: &str, permit: &Permit) -> Result<(bool, String)> {
    let p = clean(path)?;
    ensure!(!exists(&p)?, "{} already exists", p.display());
    ensure_folder(&p)?;
    permit.check()?;
    std::fs::create_dir(&p).map_err(|e| plain(e, &p))?;
    Ok((p.is_dir(), format!("Created {}", p.display())))
}

pub fn create_file(path: &str, text: &str, permit: &Permit) -> Result<(bool, String)> {
    let p = clean(path)?;
    ensure!(!exists(&p)?, "{} already exists", p.display());
    ensure_folder(&p)?;
    permit.check()?;
    let bytes = office::build(path, text).unwrap_or_else(|| text.as_bytes().to_vec());
    std::fs::File::create_new(&p).and_then(|mut f| std::io::Write::write_all(&mut f, &bytes)).map_err(|e| plain(e, &p))?;
    Ok((std::fs::read(&p).map_err(|e| plain(e, &p))? == bytes, format!("Saved {}", p.display())))
}

pub fn transfer(from: &str, to: &str, copying: bool, permit: &Permit) -> Result<(bool, String)> {
    let (from, mut to) = (clean(from)?, clean(to)?);
    ensure!(exists(&from)?, "{} does not exist", from.display());
    if !copying { ensure_expendable(&from)?; }
    let id = |p: &Path| p.symlink_metadata().ok().map(|m| (m.dev(), m.ino()));
    // "Move it to Documents" means into that folder. Another spelling of the same name is a rename.
    let same = id(&from) == id(&to) && from.as_os_str().to_ascii_lowercase() == to.as_os_str().to_ascii_lowercase();
    if to.is_dir() && !same { to.push(from.file_name().ok_or_else(|| anyhow!("{} cannot be copied", from.display()))?); }
    ensure!(!exists(&to)? || (same && !copying && from != to), "{} already exists", to.display());
    ensure_folder(&to)?;
    let inside = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.into());
    ensure!(same || !inside(to.parent().unwrap_or(&to)).starts_with(inside(&from)) || from.is_symlink(), "a folder cannot go into itself");
    permit.check()?;
    if copying { copy(&from, &to, permit)?; }
    else if same { std::fs::rename(&from, &to).map_err(|e| plain(e, &to))?; }
    else if let Err(e) = rename(&from, &to) {
        if e.raw_os_error() != Some(libc::EXDEV) { return Err(plain(e, if exists(&to)? { &to } else { &from })); }
        // To another disk.
        copy(&from, &to, permit)?;
        wipe(&from, permit).with_context(|| format!("it was copied to {}, but the old one is still there", to.display()))?;
    }
    Ok((exists(&to)? && (copying || same || !exists(&from)?), format!("{} {}", if copying { "Copied to" } else { "Moved to" }, to.display())))
}

pub fn delete(path: &str, permanent: bool, permit: &Permit) -> Result<(bool, String)> {
    let p = clean(path)?;
    ensure!(exists(&p)?, "{} does not exist", p.display());
    ensure_expendable(&p)?;
    permit.check()?;
    if permanent { wipe(&p, permit)?; return Ok((!exists(&p)?, format!("Permanently deleted {}", p.display()))); }
    let (url, mut bin) = (NSURL::fileURLWithPath(&NSString::from_str(p.to_str().context("this name cannot be used")?)), None);
    if let Err(e) = NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, Some(&mut bin)) {
        // The reason below it says whether it was a matter of permission.
        let denied = e.code() == 513 || e.code() == 257;
        if denied { return Err(plain(ErrorKind::PermissionDenied.into(), &p)); }
        bail!("this cannot go to the Trash, so nothing was deleted: {}", e.localizedDescription());
    }
    Ok((!exists(&p)? && bin.is_some(), format!("Moved to the Trash: {}", p.display())))
}

/// Spotlight's own syntax, with nothing of the user's words that it could take for its own.
fn question(words: &[String]) -> String {
    words.iter().map(|w| format!("kMDItemFSName == \"*{}*\"cd", w.replace('\\', "\\\\").replace('"', "\\\"").replace('*', "\\*"))).collect::<Vec<_>>().join(" && ")
}
fn spotlight(home: &Path, words: &[String], out: &Sender<PathBuf>) -> Result<()> {
    let mut child = Command::new("/usr/bin/mdfind").arg("-onlyin").arg(home).arg(question(words)).stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn()?;
    for l in BufReader::new(child.stdout.take().context("no answer")?).lines() { if out.send(l?.into()).is_err() { break; } }
    let _ = child.kill();
    let _ = child.wait();
    Ok(())
}

pub fn search(query: &str, permit: &Permit) -> Result<(String, serde_json::Value)> {
    let hits = find::search_in(home(), query, permit, spotlight)?;
    if hits.is_empty() && let Some(e) = ["Desktop", "Documents", "Downloads"].iter().find_map(|f| { let p = home().join(f); std::fs::read_dir(&p).err().filter(|e| e.kind() == ErrorKind::PermissionDenied).map(|e| plain(e, &p)) }) { bail!("nothing was found, but not everything could be searched: {e}"); }
    Ok(find::told(query, &hits))
}

#[cfg(test)]
mod tests {
    use super::*;
    use skyfall_core::Gate;

    fn s(p: &Path) -> &str { p.to_str().unwrap() }

    #[test]
    fn precious_folders_are_protected() {
        let home = home();
        for p in ["/", "/Users", "/Applications", "/System/Library/Fonts", "/usr/bin/true", "/etc", "/Volumes", "/Library", s(&home), &s(&home).to_uppercase(), s(&home.join("Library")), s(&home.join("Desktop"))] { assert!(ensure_expendable(Path::new(p)).is_err(), "{p}"); }
        assert!(ensure_expendable(&home.join("Documents/x")).is_ok());
    }
    #[test]
    fn spotlight_is_asked_for_names_only() { assert_eq!(question(&["a\"b".into(), "*".into()]), r#"kMDItemFSName == "*a\"b*"cd && kMDItemFSName == "*\**"cd"#); }

    #[test]
    fn operations_verify_never_overwrite_and_obey_cancel() {
        let d = std::env::temp_dir().join(format!("skyfall-ops-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (gate, p) = (Gate::new(), Gate::new().permit());
        let (dir, a, b) = (d.join("new folder"), d.join("a.txt"), d.join("b.txt"));
        assert!(create_folder(s(&dir), &p).unwrap().0 && dir.is_dir() && create_folder(s(&dir), &p).is_err());
        let note = dir.join("note.txt");
        assert!(create_file(s(&note), "one\ntwo", &p).unwrap().0);
        assert!(create_file(s(&note), "other", &p).is_err() && std::fs::read_to_string(&note).unwrap() == "one\ntwo", "never replaces a file");
        assert!(create_file(s(&dir.join("no/a.txt")), "x", &p).is_err() && create_file(&format!("{}/../x.txt", s(&dir)), "x", &p).is_err());
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        assert!(transfer(s(&a), s(&b), true, &p).is_err() && transfer(s(&a), s(&b), false, &p).is_err());
        assert!(rename(&a, &b).is_err() && copy(&a, &b, &p).is_err(), "not even if it appeared after the check");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "b");
        assert!(transfer(s(&a), s(&dir), true, &p).unwrap().0 && dir.join("a.txt").exists() && a.exists());
        assert!(transfer(s(&a), s(&dir.join("moved.txt")), false, &p).unwrap().0 && !a.exists());
        std::os::unix::fs::symlink("/usr/bin/true", dir.join("link")).unwrap();
        assert!(transfer(s(&dir), s(&d.join("copy")), true, &p).unwrap().0 && d.join("copy/moved.txt").exists() && d.join("copy/link").is_symlink());
        assert!(transfer(s(&dir), s(&dir.join("deeper")), true, &p).is_err() && transfer(s(&dir), s(&dir.join("deeper")), false, &p).is_err());
        assert!(transfer(s(&b), s(&d.join("B.TXT")), false, &p).unwrap().0);
        let b = d.join("B.TXT");
        let stopped = gate.permit();
        gate.cancel_all();
        assert!(delete(s(&b), true, &stopped).unwrap_err().is::<skyfall_core::Halt>() && copy(&b, &d.join("c"), &stopped).is_err() && b.exists());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3, "nothing half done is left");
        assert!(delete(s(&b), true, &p).unwrap().0 && !b.exists());
        // What a link points to stays.
        assert!(delete(s(&d.join("copy")), true, &p).unwrap().0 && Path::new("/usr/bin/true").exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
