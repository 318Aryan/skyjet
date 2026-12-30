//! Installed applications, from the shell's own Applications folder.
use anyhow::{Result, bail, ensure};
use skyfall_core::{AppEntry, Permit, WindowInfo};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError, atomic::{AtomicBool, Ordering::SeqCst}, mpsc::Receiver},
    time::{Duration, Instant},
};
use windows::Win32::{
    Storage::EnhancedStorage::PKEY_Link_TargetParsingPath,
    System::Com::CoTaskMemFree,
    UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
};
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR};

const STALE: Duration = Duration::from_secs(120);

type Listener = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct State { list: Arc<Vec<AppEntry>>, loaded: Option<Instant>, listeners: Vec<Listener> }

#[derive(Default)]
pub struct Registry { state: Mutex<State>, loading: AtomicBool }

impl Registry {
    pub fn refresh(self: &Arc<Self>) {
        if self.loading.swap(true, SeqCst) { return; }
        let me = self.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(enumerate).unwrap_or_else(|_| Err(anyhow::anyhow!("panicked")));
            let mut tell = vec![];
            {
                let mut s = me.state.lock().unwrap_or_else(PoisonError::into_inner);
                let first = s.loaded.replace(Instant::now()).is_none();
                match r {
                    Ok(list) => {
                        if first || *s.list != list { tell = s.listeners.clone(); }
                        s.list = Arc::new(list);
                    }
                    Err(e) => tracing::warn!("could not list applications: {e:#}"),
                }
            }
            me.loading.store(false, SeqCst);
            // Outside the lock, so that a listener may call `list`.
            tell.iter().for_each(|f| f());
        });
    }

    pub fn on_changed(&self, f: Listener) {
        let loaded = {
            let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            s.listeners.push(f.clone());
            s.loaded.is_some()
        };
        if loaded { f(); }
    }

    /// Returns at once, except right after start-up when the first listing may still be running.
    pub fn list(self: &Arc<Self>) -> Arc<Vec<AppEntry>> {
        let read = || { let s = self.state.lock().unwrap_or_else(PoisonError::into_inner); (s.list.clone(), s.loaded) };
        crate::poll(Duration::from_secs(3), || read().1.is_some());
        let (list, loaded) = read();
        if loaded.is_some_and(|t| t.elapsed() > STALE) { self.refresh(); }
        list
    }
}

/// Copies and frees a shell-allocated string.
pub fn take(p: PWSTR) -> String {
    unsafe {
        let s = String::from_utf16_lossy(p.as_wide());
        CoTaskMemFree(Some(p.0.cast()));
        s
    }
}

fn noise(name: &str, id: &str) -> bool {
    let n = name.to_lowercase();
    let word = |w: &str| n.split(|c: char| !c.is_alphanumeric()).any(|x| x == w);
    let i = id.to_lowercase();
    ["uninstall", "uninstaller", "readme", "help", "website", "documentation", "changelog"].iter().any(|w| word(w))
        || n.contains("read me") || n.contains("release notes")
        || i.contains("://") || [".chm", ".txt", ".url", ".html", ".htm", ".pdf", ".rtf"].iter().any(|e| i.ends_with(e))
}

fn enumerate() -> Result<Vec<AppEntry>> {
    let _sta = crate::sta()?;
    let mut found: Vec<(AppEntry, Option<String>)> = vec![];
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut batch = [const { None }; 32];
            let mut n = 0;
            // S_FALSE marks the last, partly filled batch.
            items.Next(&mut batch, Some(&mut n))?;
            for item in batch.into_iter().flatten() {
                let (Ok(name), Ok(id)) = (item.GetDisplayName(SIGDN_NORMALDISPLAY), item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)) else { continue };
                let (name, id) = (take(name), take(id));
                if name.is_empty() || noise(&name, &id) { continue; }
                let exe = item.cast::<IShellItem2>().and_then(|i| i.GetString(&PKEY_Link_TargetParsingPath)).ok().map(take)
                    .and_then(|p| Some(p.to_lowercase().strip_suffix(".exe")?.rsplit('\\').next()?.to_owned()))
                    // Shortcuts to folders run through Explorer.
                    .filter(|e| e != "explorer");
                found.push((AppEntry { id, name, aliases: vec![] }, exe));
            }
            if (n as usize) < 32 { break; }
        }
    }
    ensure!(!found.is_empty(), "the Applications folder is empty");
    let mut all = with_aliases(found);
    all.extend(pages());
    Ok(all)
}

/// Places of Windows that are opened by name just like an app: address and names, the first of which is shown.
const PAGES: &[(&str, &str)] = &[
    ("shell:RecycleBinFolder", "Recycle Bin|trash|trash can|bin"),
    ("ms-settings:bluetooth", "Bluetooth settings|bluetooth setting"), ("ms-settings:network-wifi", "WiFi settings|wi fi settings|wifi setting"), ("ms-settings:network-status", "Network settings|internet settings"),
    ("ms-settings:display", "Display settings|screen settings|brightness settings|resolution settings"), ("ms-settings:sound", "Sound settings|audio settings|volume settings|speaker settings|microphone settings"),
    ("ms-settings:powersleep", "Power settings|battery settings|sleep settings"), ("ms-settings:windowsupdate", "Windows Update|windows update settings|update settings|windows updates"),
    ("ms-settings:mousetouchpad", "Mouse settings|settings for the mouse|touchpad settings"), ("ms-settings:typing", "Keyboard settings|typing settings"), ("ms-settings:printers", "Printer settings|printers"),
    ("ms-settings:notifications", "Notification settings|notifications settings"), ("ms-settings:storagesense", "Storage settings|disk space settings"),
    ("ms-settings:dateandtime", "Date and time settings|date settings|time settings|clock settings"), ("ms-settings:regionlanguage", "Language settings|region settings"),
    ("ms-settings:personalization-background", "Wallpaper settings|background settings|desktop background"), ("ms-settings:personalization", "Personalization settings|theme settings"), ("ms-settings:taskbar", "Taskbar settings"),
    ("ms-settings:appsfeatures", "Installed apps|installed apps list|apps settings|app settings"), ("ms-settings:defaultapps", "Default apps|default apps settings"), ("ms-settings:startupapps", "Startup apps|startup settings"),
    ("ms-settings:yourinfo", "Account settings"), ("ms-settings:privacy", "Privacy settings"), ("ms-settings:easeofaccess", "Accessibility settings"), ("ms-settings:about", "About this PC|pc info|system info"),
];

fn pages() -> impl Iterator<Item = AppEntry> {
    PAGES.iter().map(|(id, names)| { let mut names = names.split('|').map(str::to_owned); AppEntry { id: (*id).into(), name: names.next().unwrap_or_default(), aliases: names.collect() } })
}

/// Its window: Settings has the same one for all pages, and the Recycle Bin is a folder.
pub fn is_page(app: &AppEntry) -> bool { PAGES.iter().any(|p| p.0 == app.id) }
fn is_page_window(app: &AppEntry, w: &WindowInfo) -> bool {
    if app.id.starts_with("shell:") { w.app == "explorer" && w.title.contains(&app.name) } else { matches!(w.app.as_str(), "applicationframehost" | "systemsettings") }
}

/// "Google Chrome" also answers to "chrome". Executables shared by several entries (cmd, java) say nothing.
fn with_aliases(found: Vec<(AppEntry, Option<String>)>) -> Vec<AppEntry> {
    let mut uses: HashMap<String, u32> = HashMap::new();
    for exe in found.iter().filter_map(|f| f.1.as_ref()) { *uses.entry(exe.clone()).or_default() += 1; }
    found.into_iter().map(|(mut a, exe)| {
        let n = a.name.to_lowercase();
        let short = ["microsoft ", "google ", "mozilla ", "adobe "].iter().find_map(|v| n.strip_prefix(v)).map(str::to_owned);
        a.aliases = short.into_iter().chain(exe.filter(|e| uses[e] == 1)).filter(|x| *x != n).collect();
        a.aliases.dedup();
        a
    }).collect()
}

/// Opens a file, link or shell item with its default handler. Never goes through a command interpreter.
/// Returns at once: the window is often there well before Windows reports back.
pub fn shell_open(target: &str, permit: &Permit) -> Receiver<Result<()>> {
    let (file, permit) = (HSTRING::from(target), permit.clone());
    crate::start(move || {
        let _sta = crate::sta()?;
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        permit.check()?;
        // Lets the new window come to the front although we are a background process.
        crate::input::nudge();
        if let Err(e) = unsafe { ShellExecuteExW(&mut info) } { bail!("Windows could not open it: {}", e.message()); }
        Ok(())
    })
}

pub fn is_window_of(app: &AppEntry, w: &WindowInfo) -> bool {
    if is_page(app) { return is_page_window(app, w); }
    let name = app.name.to_lowercase();
    w.app == name || app.aliases.contains(&w.app) || w.title.to_lowercase().contains(&name)
        || crate::win::aumid_of(w.pid).is_some_and(|a| a.eq_ignore_ascii_case(&app.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_skipped_but_real_apps_stay() {
        for (n, i) in [("Uninstall Foo", "x"), ("Foo Help", "x"), ("README", "x"), ("Node.js website", "https://nodejs.org/"), ("Manual", "C:\\a\\m.chm")] {
            assert!(noise(n, i), "{n}");
        }
        for n in ["Notepad", "Helpdesk Pro", "Visual Studio Code"] { assert!(!noise(n, "Some.App"), "{n}"); }
    }

    #[test]
    fn aliases_drop_vendor_and_shared_executables() {
        let e = |n: &str, x: &str| (AppEntry { id: n.into(), name: n.into(), aliases: vec![] }, Some(x.to_string()));
        let v = with_aliases(vec![e("Google Chrome", "chrome"), e("Git CMD", "cmd"), e("Command Prompt", "cmd"), e("Microsoft Edge", "msedge")]);
        assert_eq!(v[0].aliases, ["chrome"]);
        assert!(v[1].aliases.is_empty() && v[2].aliases.is_empty());
        assert_eq!(v[3].aliases, ["edge", "msedge"]);
    }
}
