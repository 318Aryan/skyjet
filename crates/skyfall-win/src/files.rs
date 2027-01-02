//! File search and file operations through the shell.
use crate::{apps::take, find::search_in};
use anyhow::{Result, anyhow, bail, ensure};
use skyfall_core::{Permit, clean_path as clean};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc::Sender},
    time::Duration,
};
use windows::Win32::{
    Foundation::E_ABORT,
    Storage::{EnhancedStorage::PKEY_ItemNameDisplay, FileSystem::FILE_ATTRIBUTE_DIRECTORY},
    System::{
        Com::{CLSCTX_ALL, CoCreateInstance},
        Search::{CONDITION_CREATION_DEFAULT, Common::{CT_AND_CONDITION, COP_VALUE_CONTAINS}, ConditionFactory, ICondition, IConditionFactory2},
    },
    UI::Shell::*,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, Ref};

/// Unlike `Path::exists`, true for broken links as well.
fn exists(p: &Path) -> bool { p.symlink_metadata().is_ok() }

/// Losing one of these would wreck Windows or the user's account.
fn ensure_expendable(p: &Path) -> Result<()> {
    // The real place, whatever short name or link leads there.
    let low = |p: &Path| PathBuf::from(p.canonicalize().unwrap_or_else(|_| p.into()).to_string_lossy().trim_start_matches(r"\\?\").to_lowercase());
    let mine = low(p);
    ensure!(p.parent().is_some(), "Skyjet will not move or delete a whole drive");
    for v in ["USERPROFILE", "SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"] {
        if let Some(keep) = std::env::var_os(v) && low(Path::new(&keep)).starts_with(&mine) { bail!("Skyjet will not move or delete {}", p.display()); }
    }
    for id in [&FOLDERID_Desktop, &FOLDERID_Documents, &FOLDERID_Downloads, &FOLDERID_Pictures, &FOLDERID_Music, &FOLDERID_Videos, &FOLDERID_RoamingAppData, &FOLDERID_LocalAppData] {
        if known(id).is_ok_and(|k| low(&k).starts_with(&mine)) { bail!("Skyjet will not move or delete {}", p.display()); }
    }
    if std::env::var_os("SystemRoot").is_some_and(|w| mine.starts_with(low(Path::new(&w)))) { bail!("Skyjet will not move or delete what belongs to Windows"); }
    Ok(())
}

fn item(p: &Path) -> Result<IShellItem> { Ok(unsafe { SHCreateItemFromParsingName(&HSTRING::from(p), None) }?) }

pub fn known(id: &windows::core::GUID) -> Result<PathBuf> { Ok(take(unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }?).into()) }

/// Where the user's own folders really are; OneDrive moves some of them.
pub fn folders() -> String {
    [&FOLDERID_Desktop, &FOLDERID_Documents, &FOLDERID_Downloads, &FOLDERID_Pictures].iter().filter_map(|id| known(id).ok()).map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")
}

#[derive(Default)]
struct Report { created: Vec<PathBuf>, recycled: bool, no_bin: bool }

/// Asks the permit before every single item, and stops a "recycle" that Windows would turn into a real delete.
#[windows::core::implement(IFileOperationProgressSink)]
struct Sink { permit: Permit, permanent: bool, report: Arc<Mutex<Report>> }

impl Sink {
    fn go(&self) -> windows::core::Result<()> { self.permit.check().map_err(|_| E_ABORT.into()) }
    fn made(&self, r: HRESULT, i: Ref<IShellItem>) -> windows::core::Result<()> {
        if r.is_ok() && let Some(i) = i.as_ref() && let Ok(p) = unsafe { i.GetDisplayName(SIGDN_FILESYSPATH) } {
            self.report.lock().unwrap().created.push(take(p).into());
        }
        Ok(())
    }
}

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> windows::core::Result<()> { Ok(()) }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> { Ok(()) }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> { self.go() }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> { Ok(()) }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> { self.go() }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, r: HRESULT, i: Ref<IShellItem>) -> windows::core::Result<()> { self.made(r, i) }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> { self.go() }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, r: HRESULT, i: Ref<IShellItem>) -> windows::core::Result<()> { self.made(r, i) }
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
        if !self.permanent && flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            self.report.lock().unwrap().no_bin = true;
            return Err(E_ABORT.into());
        }
        self.go()
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, r: HRESULT, bin: Ref<IShellItem>) -> windows::core::Result<()> {
        if r.is_ok() && bin.is_some() { self.report.lock().unwrap().recycled = true; }
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> { self.go() }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, r: HRESULT, i: Ref<IShellItem>) -> windows::core::Result<()> { self.made(r, i) }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> { self.go() }
    fn ResetTimer(&self) -> windows::core::Result<()> { Ok(()) }
    fn PauseTimer(&self) -> windows::core::Result<()> { Ok(()) }
    fn ResumeTimer(&self) -> windows::core::Result<()> { Ok(()) }
}

fn perform(permit: &Permit, permanent: bool, queue: impl FnOnce(&IFileOperation) -> Result<()> + Send + 'static) -> Result<Report> {
    let permit = permit.clone();
    // No time limit: a large copy takes as long as it takes, and cancelling reaches it through the sink.
    crate::timed(Duration::MAX, "", move || {
        let _sta = crate::sta()?;
        let report = Arc::new(Mutex::new(Report::default()));
        let result = unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            let recycle = if permanent { FILEOPERATION_FLAGS(0) } else { FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO };
            // Renaming is the safety net for a file that appears after our own check.
            op.SetOperationFlags(FOF_SILENT | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_RENAMEONCOLLISION | FOFX_EARLYFAILURE | recycle)?;
            let sink: IFileOperationProgressSink = Sink { permit: permit.clone(), permanent, report: report.clone() }.into();
            op.Advise(&sink)?;
            queue(&op)?;
            permit.check()?;
            op.PerformOperations().and_then(|_| op.GetAnyOperationsAborted())
        };
        permit.check()?;
        let report = std::mem::take(&mut *report.lock().unwrap());
        ensure!(!report.no_bin, "this cannot go to the Recycle Bin, so nothing was deleted");
        match result {
            Ok(aborted) => ensure!(!aborted.as_bool(), "Windows stopped before finishing"),
            Err(e) => bail!("Windows could not do it: {}", e.message()),
        }
        Ok(report)
    })
}

fn split(p: &Path) -> Result<(PathBuf, HSTRING)> {
    let (Some(parent), Some(name)) = (p.parent(), p.file_name()) else { bail!("{} is not a valid destination", p.display()) };
    ensure!(parent.is_dir(), "the folder {} does not exist", parent.display());
    Ok((parent.into(), HSTRING::from(name)))
}

fn done(r: Report, want: &Path, verb: &str) -> (bool, String) {
    // A folder's contents are reported too; only the item beside `want` is the one asked for.
    let path = r.created.into_iter().find(|p| p.parent() == want.parent()).unwrap_or_else(|| want.into());
    (exists(&path), format!("{verb} {}", path.display()))
}

pub fn create_folder(path: &str, permit: &Permit) -> Result<(bool, String)> {
    let p = clean(path)?;
    ensure!(!exists(&p), "{} already exists", p.display());
    let (parent, name) = split(&p)?;
    let r = perform(permit, false, move |op| Ok(unsafe { op.NewItem(&item(&parent)?, FILE_ATTRIBUTE_DIRECTORY.0, &name, None, None) }?))?;
    Ok(done(r, &p, "Created"))
}

pub fn create_file(path: &str, text: &str, permit: &Permit) -> Result<(bool, String)> {
    let p = clean(path)?;
    // A colon would write into a hidden part of another file.
    ensure!(p.file_name().is_some_and(|n| !n.to_string_lossy().contains(':')), "{} is not a file name", p.display());
    ensure!(p.parent().is_some_and(Path::is_dir), "the folder for {} does not exist", p.display());
    ensure!(!exists(&p), "{} already exists", p.display());
    permit.check()?;
    let bytes = crate::office::build(path, text).unwrap_or_else(|| text.as_bytes().to_vec());
    std::io::Write::write_all(&mut std::fs::File::create_new(&p)?, &bytes)?;
    Ok((std::fs::read(&p)? == bytes, format!("Saved {}", p.display())))
}

pub fn transfer(from: &str, to: &str, copy: bool, permit: &Permit) -> Result<(bool, String)> {
    let (from, mut to) = (clean(from)?, clean(to)?);
    ensure!(exists(&from), "{} does not exist", from.display());
    if !copy { ensure_expendable(&from)?; }
    // "Move it to Documents" means into that folder. A change of letter case alone is a rename.
    let same = from.as_os_str().eq_ignore_ascii_case(to.as_os_str());
    if to.is_dir() && !same { to.push(from.file_name().ok_or_else(|| anyhow!("{} cannot be copied", from.display()))?); }
    ensure!(!exists(&to) || (same && !copy && from != to), "{} already exists", to.display());
    let (parent, name) = split(&to)?;
    let source = from.clone();
    let r = perform(permit, false, move |op| {
        let (what, dir) = (item(&source)?, item(&parent)?);
        Ok(unsafe { if copy { op.CopyItem(&what, &dir, &name, None) } else { op.MoveItem(&what, &dir, &name, None) } }?)
    })?;
    let (there, detail) = done(r, &to, if copy { "Copied to" } else { "Moved to" });
    Ok((there && (copy || same || !exists(&from)), detail))
}

pub fn delete(path: &str, permanent: bool, permit: &Permit) -> Result<(bool, String)> {
    let p = clean(path)?;
    ensure!(exists(&p), "{} does not exist", p.display());
    ensure_expendable(&p)?;
    let target = p.clone();
    let r = perform(permit, permanent, move |op| Ok(unsafe { op.DeleteItem(&item(&target)?, None) }?))?;
    let verb = if permanent { "Permanently deleted" } else { "Moved to the Recycle Bin:" };
    Ok((!exists(&p) && (permanent || r.recycled), format!("{verb} {}", p.display())))
}

fn index_search(home: &Path, words: &[String], out: &Sender<PathBuf>) -> Result<()> {
    let _sta = crate::sta()?;
    unsafe {
        let make: IConditionFactory2 = CoCreateInstance(&ConditionFactory, None, CLSCTX_ALL)?;
        let each = words.iter().map(|w| make.CreateStringLeaf::<_, _, ICondition>(&PKEY_ItemNameDisplay, COP_VALUE_CONTAINS, &HSTRING::from(w), None, CONDITION_CREATION_DEFAULT).map(Some))
            .collect::<windows::core::Result<Vec<_>>>()?;
        let all: ICondition = make.CreateCompoundFromArray(CT_AND_CONDITION, &each, CONDITION_CREATION_DEFAULT)?;
        let search: ISearchFolderItemFactory = CoCreateInstance(&SearchFolderItemFactory, None, CLSCTX_ALL)?;
        let scope: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item(home)?)?;
        search.SetScope(&scope)?;
        search.SetCondition(&all)?;
        let items: IEnumShellItems = search.GetShellItem::<IShellItem>()?.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut one = [None];
            let mut n = 0;
            items.Next(&mut one, Some(&mut n))?;
            let [Some(i)] = one else { return Ok(()) };
            if let Ok(p) = i.GetDisplayName(SIGDN_FILESYSPATH) && out.send(take(p).into()).is_err() { return Ok(()); }
        }
    }
}

pub fn search(query: &str, permit: &Permit) -> Result<(String, serde_json::Value)> {
    let home = std::env::var_os("USERPROFILE").ok_or_else(|| anyhow!("no user folder"))?;
    let hits = search_in(home.into(), query, permit, index_search)?;
    Ok(crate::find::told(query, &hits))
}

#[cfg(test)]
mod tests {
    use super::*;
    use skyfall_core::Gate;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("skyfall-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn s(p: &Path) -> &str { p.to_str().unwrap() }

    #[test]
    fn paths_are_normalized_or_refused() {
        assert_eq!(clean(r#" "C:/a/../b/x.bat. " "#).unwrap(), Path::new(r"C:\b\x.bat"));
        for bad in ["notes.txt", "::{645FF040-5081-101B-9F08-00AA002F954E}", "shell:startup", r"\\.\PhysicalDrive0", r"\\?\C:\x", "C:x", ""] { assert!(clean(bad).is_err(), "{bad}"); }
    }

    #[test]
    fn precious_folders_are_protected() {
        let home = std::env::var("USERPROFILE").unwrap();
        for p in ["C:\\", "c:\\users", &home, &home.to_uppercase(), "C:\\WINDOWS", "C:\\Windows\\System32\\drivers", "C:\\PROGRA~1", &format!("{home}\\AppData")] { assert!(ensure_expendable(Path::new(p)).is_err(), "{p}"); }
        assert!(ensure_expendable(&Path::new(&home).join("Documents\\x")).is_ok());
    }

    #[test]
    fn operations_verify_never_overwrite_and_obey_cancel() {
        let d = scratch("ops");
        let gate = Gate::new();
        let p = gate.permit();
        let (dir, a, b) = (d.join("new folder"), d.join("a.txt"), d.join("b.txt"));
        assert!(create_folder(s(&dir), &p).unwrap().0 && dir.is_dir());
        assert!(create_folder(s(&dir), &p).is_err());
        let note = dir.join("note.txt");
        assert!(create_file(s(&note), "one\ntwo", &p).unwrap().0);
        assert!(create_file(s(&note), "other", &p).is_err() && std::fs::read_to_string(&note).unwrap() == "one\ntwo", "never replaces a file");
        assert!(create_file(s(&dir.join("a.txt:b.txt")), "x", &p).is_err() && create_file(s(&dir.join("no\\a.txt")), "x", &p).is_err());
        std::fs::remove_file(&note).unwrap();
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        assert!(transfer(s(&a), s(&b), true, &p).is_err() && transfer(s(&a), s(&b), false, &p).is_err());
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "b");
        assert!(transfer(s(&a), s(&dir), true, &p).unwrap().0 && dir.join("a.txt").exists() && a.exists());
        assert!(transfer(s(&a), s(&dir.join("moved.txt")), false, &p).unwrap().0 && !a.exists());
        // A folder's contents must not be mistaken for the folder itself.
        let (ok, detail) = transfer(s(&dir), s(&d.join("copy")), true, &p).unwrap();
        assert!(ok && d.join("copy\\moved.txt").exists() && detail.ends_with("copy"), "{detail}");
        assert!(transfer(s(&b), s(&d.join("B.TXT")), false, &p).unwrap().0);
        gate.cancel_all();
        assert!(delete(s(&b), true, &p).unwrap_err().is::<skyfall_core::Halt>() && b.exists());
        assert!(delete(s(&b), true, &gate.permit()).unwrap().0 && !b.exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
