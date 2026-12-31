//! Brings along what was saved while Skyjet was called Skyfall. The old copies stay where they are.
use anyhow::{Context, Result};
use keyring::Error::NoEntry;
use skyjet_brain::Store;
use skyjet_core::{lock, old_data};
use std::{path::Path, sync::Mutex};
use windows::{Win32::{Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE}, System::Threading::CreateMutexW, UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW}}, core::{HSTRING, PCWSTR, w}};

/// Runs before anything opens the new folder. True if something was brought. The database comes last: once it is there, all is.
pub fn bring(data: &Path) -> Result<bool> {
    let Some(old) = old_data(data) else { return Ok(false) };
    // An empty file is what a tool that only looked for the database leaves behind.
    if std::fs::metadata(data.join("skyjet.db")).is_ok_and(|m| m.len() > 0) || !old.join("skyfall.db").exists() { return Ok(false); }
    std::fs::create_dir_all(data)?;
    // Says only that browsers were allowed to start Skyjet; its content is written anew at every start.
    if old.join("browser-host.json").exists() { std::fs::copy(old.join("browser-host.json"), data.join("browser-host.json"))?; }
    // On another drive they are used where they are, see `model_dir`.
    let _ = link(&old.join("models"), &data.join("models"));
    Store::copy(&old.join("skyfall.db"), &data.join("skyjet.db"))?;
    Ok(true)
}

/// The same files under a second name, so gigabytes of models take no more room.
fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for f in std::fs::read_dir(from)? {
        let (a, b) = { let f = f?; (f.path(), to.join(f.file_name())) };
        if a.is_dir() { link(&a, &b)?; } else if !b.exists() { std::fs::hard_link(a, b)?; }
    }
    Ok(())
}

/// What an older version still writes would be left behind, and both would act on the same shortcuts.
/// Held until Skyjet ends, so an older one that is opened meanwhile takes itself for a second start and closes.
pub fn alone(data: &Path) -> Result<()> {
    if old_data(data).is_none() { return Ok(()); }
    hold(w!("app.skyfall.desktop-sim")).context("An older version is still running. Quit it from its icon beside the clock, then open Skyjet again.").map(|_| ())
}
/// None if another program has it, also one that runs as administrator.
fn hold(name: PCWSTR) -> Option<HANDLE> {
    unsafe {
        let h = CreateMutexW(None, false, name).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS { let _ = CloseHandle(h); return None; }
        Some(h)
    }
}

/// There is no window yet, and going on would look as if everything was lost.
pub fn give_up(e: &anyhow::Error) -> ! {
    unsafe { MessageBoxW(None, &HSTRING::from(format!("Skyjet could not start. Nothing was lost.\n\n{e:#}")), w!("Skyjet"), MB_OK | MB_ICONWARNING) };
    std::process::exit(1)
}

/// A secret in Windows Credential Manager, which may still be under the old name.
pub struct Secret { new: keyring::Entry, old: keyring::Entry }
/// Otherwise a secret that is just being deleted could be copied back.
static ONE: Mutex<()> = Mutex::new(());

pub fn secret(name: &str) -> keyring::Result<Secret> { Secret::of("Skyjet", "Skyfall", name) }
impl Secret {
    fn of(new: &str, old: &str, name: &str) -> keyring::Result<Self> { Ok(Self { new: keyring::Entry::new(new, name)?, old: keyring::Entry::new(old, name)? }) }
    pub fn get(&self) -> keyring::Result<String> {
        let _one = lock(&ONE);
        match self.new.get_password() {
            Err(NoEntry) => { let v = self.old.get_password()?; let _ = self.new.set_password(&v); Ok(v) }
            r => r,
        }
    }
    pub fn set(&self, v: &str) -> keyring::Result<()> { let _one = lock(&ONE); self.new.set_password(v) }
    /// Under both names, the old one first, or it would come back.
    pub fn delete(&self) -> keyring::Result<()> {
        let _one = lock(&ONE);
        for e in [&self.old, &self.new] { match e.delete_credential() { Ok(()) | Err(NoEntry) => {} Err(x) => return Err(x) } }
        Ok(())
    }
}

/// The old copy of the memory and history, which "Wipe memory" and "Clear" must reach as well.
pub fn old_store(data: &Path) -> Result<Option<Store>> {
    old_data(data).map(|o| o.join("skyfall.db")).filter(|p| p.exists()).map(|p| Store::open(p).context("the copy from before the new name could not be cleared")).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn what_was_saved_under_the_old_name_comes_along_once_and_stays_there_too() {
        let top = std::env::temp_dir().join(format!("skyjet-moved-{}", std::process::id()));
        let (old, new) = (top.join("app.skyfall.desktop"), top.join("app.skyjet.desktop"));
        assert!(!bring(&new).unwrap() && !new.exists(), "a new user");
        fs::create_dir_all(old.join("models/deep")).unwrap();
        fs::write(old.join("models/deep/m.onnx"), "model").unwrap();
        fs::write(old.join("browser-host.json"), "{}").unwrap();
        // Still open, with its latest changes only in the file beside it.
        let before = Store::open(old.join("skyfall.db")).unwrap();
        before.put("alias", "my editor", "notepad").unwrap();
        // An earlier try was cut off in the middle.
        fs::create_dir_all(new.join("models/deep")).unwrap();
        fs::write(new.join("skyjet.db.part"), "half").unwrap();
        fs::write(new.join("skyjet.db"), "").unwrap();
        assert!(bring(&new).unwrap());
        assert_eq!(fs::read(new.join("models/deep/m.onnx")).unwrap(), b"model");
        assert!(skyjet_win::web::allowed(&new) && !new.join("skyjet.db.part").exists());
        let now = Store::open(new.join("skyjet.db")).unwrap();
        assert_eq!(now.list("alias").unwrap()[0].value, "notepad");
        // What is newer under the new name is never overwritten.
        now.put("alias", "my editor", "code").unwrap();
        assert!(!bring(&new).unwrap());
        assert_eq!(now.list("alias").unwrap()[0].value, "code");
        assert_eq!(before.list("alias").unwrap()[0].value, "notepad");
        assert!(old.join("models/deep/m.onnx").exists() && old.join("browser-host.json").exists());
        old_store(&new).unwrap().unwrap().wipe_all().unwrap();
        assert!(before.list("alias").unwrap().is_empty());
        assert!(!bring(&top.join("elsewhere")).unwrap(), "a test or portable copy is left alone");
        drop((before, now));
        // A damaged file is handed over as it is; opening it then tells the user.
        fs::remove_file(new.join("skyjet.db")).unwrap();
        fs::write(old.join("skyfall.db"), "not a database, but longer than its header would have to be".repeat(20)).unwrap();
        assert!(bring(&new).unwrap() && Store::open(new.join("skyjet.db")).unwrap().notice().is_some() && old.join("skyfall.db").exists());
        fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn a_move_that_fails_or_stops_anywhere_loses_nothing_and_is_done_again() {
        let top = std::env::temp_dir().join(format!("skyjet-cut-{}", std::process::id()));
        let (old, new) = (top.join("app.skyfall.desktop"), top.join("app.skyjet.desktop"));
        fs::create_dir_all(old.join("models")).unwrap();
        fs::write(old.join("models/m.onnx"), "model").unwrap();
        fs::write(old.join("browser-host.json"), "{}").unwrap();
        let before = Store::open(old.join("skyfall.db")).unwrap();
        before.put("alias", "my editor", "notepad").unwrap();
        let value = |s: &Store| s.list("alias").unwrap()[0].value.clone();
        // Nothing can be written where the copy goes, as on a full disk: no new database, so the next start tries again.
        fs::create_dir_all(new.join("skyjet.db.part")).unwrap();
        assert!(bring(&new).is_err() && !new.join("skyjet.db").exists());
        assert_eq!(value(&before), "notepad");
        fs::remove_dir(new.join("skyjet.db.part")).unwrap();
        assert!(bring(&new).unwrap() && !new.join("skyjet.db.part").exists());
        // The old version is opened again: it finds its own data, and what it adds stays there.
        before.put("alias", "my editor", "word").unwrap();
        assert!(!bring(&new).unwrap());
        assert_eq!((value(&before), value(&Store::open(new.join("skyjet.db")).unwrap())), ("word".into(), "notepad".into()));
        // After going back (scripts put the new folder aside) the next move starts from the old data again.
        fs::rename(&new, top.join("aside")).unwrap();
        assert!(bring(&new).unwrap());
        assert_eq!(value(&Store::open(new.join("skyjet.db")).unwrap()), "word");
        // Deleting the old folder later leaves the models: they are second names, not links to a place.
        drop(before);
        fs::remove_dir_all(&old).unwrap();
        assert_eq!(fs::read(new.join("models/m.onnx")).unwrap(), b"model");
        fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn an_older_version_and_this_one_never_run_together() {
        let name = HSTRING::from(format!("skyjet-test-{}", std::process::id()));
        let first = hold(PCWSTR(name.as_ptr())).unwrap();
        assert!(hold(PCWSTR(name.as_ptr())).is_none());
        unsafe { CloseHandle(first) }.unwrap();
        unsafe { CloseHandle(hold(PCWSTR(name.as_ptr())).unwrap()) }.unwrap();
    }

    #[test]
    fn a_secret_is_found_under_its_old_name_and_deleted_under_both() {
        let name = format!("made-up-{}", std::process::id());
        let s = Secret::of("Skyjet test new", "Skyjet test old", &name).unwrap();
        assert!(matches!(s.get(), Err(NoEntry)));
        s.old.set_password("one").unwrap();
        let first = (s.get().unwrap(), s.new.get_password().unwrap(), s.old.get_password().unwrap());
        s.set("two").unwrap();
        let second = (s.get().unwrap(), s.old.get_password().unwrap());
        s.delete().unwrap();
        assert_eq!(first, ("one".into(), "one".into(), "one".into()));
        assert_eq!(second, ("two".into(), "one".into()));
        assert!(matches!(s.get(), Err(NoEntry)) && matches!(s.old.get_password(), Err(NoEntry)));
    }
}
