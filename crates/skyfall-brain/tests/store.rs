use skyfall_brain::Store;
use skyfall_core::{Action, Origin, ui::{Settings, StepStatus}};
use std::{fs, path::PathBuf, sync::Arc};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("skyfall-store-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}
fn on_disk(d: &PathBuf, needle: &str) -> bool {
    fs::read_dir(d).unwrap().flatten().any(|f| fs::read(f.path()).unwrap().windows(needle.len()).any(|w| w == needle.as_bytes()))
}

#[test]
fn memory_round_trip_and_validation() {
    let s = Store::open(dir("mem").join("s.db")).unwrap();
    let id = s.put("alias", "my editor", "vs code").unwrap();
    assert_eq!(s.put("alias", "My Editor", "notepad").unwrap(), id, "same key replaces");
    assert_eq!(s.list("alias").unwrap()[0].value, "notepad");
    s.put("vocabulary", "Flipi", "").unwrap();
    assert!(s.put("nonsense", "x", "y").is_err());
    assert!(s.put("website", "x", "file:///c:/a.exe").is_err());
    assert!(s.put("workflow", "w", "[]").is_err());
    assert!(s.put("workflow", "w", r#"[{"kind":"run_shell","cmd":"x"}]"#).is_err());
    assert!(s.put("workflow", "w", r#"[{"kind":"open_url","url":"ms-settings:"}]"#).is_err());
    assert!(s.put("workflow", "w", r#"[{"kind":"focus_window","hwnd":5,"title":"x"}]"#).is_err());
    s.put("workflow", "w", r#"[{"kind":"open_url","url":"https://a.com"}]"#).unwrap();
    let snap = s.snapshot().unwrap();
    assert_eq!((snap.aliases.len(), snap.vocabulary.len(), snap.workflows.len()), (1, 1, 1));
    assert!(s.delete(id).unwrap() && !s.delete(id).unwrap());
}

#[test]
fn log_never_holds_private_text() {
    let d = dir("log");
    let s = Store::open(d.join("s.db")).unwrap();
    for a in [
        Action::TypeText { text: "SECRETtyped".into() },
        Action::SetElementText { hwnd: 1, element: 1, text: "SECRETfield".into() },
        Action::OpenUrl { url: "https://SECRETuser:pw@a.com/p?q=SECRETquery#SECRETfrag".into() },
        Action::SearchFiles { query: "SECRETfile".into() },
        Action::FocusWindow { hwnd: 1, title: "SECRETtitle".into() },
    ] { s.log_action(&a, Origin::User, StepStatus::Done).unwrap(); }
    assert_eq!(s.actions(10).unwrap()[2].label, "Open https://a.com/p");
    assert!(!on_disk(&d, "SECRET"));
    s.clear_actions().unwrap();
    assert!(s.actions(10).unwrap().is_empty());
}

#[test]
fn wipe_leaves_no_bytes() {
    let d = dir("wipe");
    let s = Store::open(d.join("s.db")).unwrap();
    for i in 0..200 { s.add_task(&format!("REMEMBERME {i}"), "completed").unwrap(); }
    s.put("preference", "REMEMBERME", "x").unwrap();
    fs::write(d.join("s.db.corrupt-1"), "REMEMBERME").unwrap();
    assert!(on_disk(&d, "REMEMBERME"));
    s.wipe_all().unwrap();
    assert!(!on_disk(&d, "REMEMBERME"));
    assert!(s.tasks(5).unwrap().is_empty());
}

#[test]
fn settings_tolerate_missing_and_bad_fields() {
    let p = dir("set").join("s.db");
    let s = Store::open(&p).unwrap();
    assert_eq!(s.load_settings().unwrap(), Settings::default());
    s.save_settings(&Settings { theme: "dark".into(), ..Default::default() }).unwrap();
    assert_eq!(s.load_settings().unwrap().theme, "dark");
    rusqlite::Connection::open(&p).unwrap()
        .execute("UPDATE settings SET json = '{\"theme\":\"light\",\"mode\":\"gone\",\"future\":1}'", []).unwrap();
    assert_eq!(s.load_settings().unwrap(), Settings { theme: "light".into(), ..Default::default() });
}

#[test]
fn listening_by_itself_ends_for_old_installs_and_stays_for_who_chooses_it() {
    let p = dir("listen").join("s.db");
    let s = Store::open(&p).unwrap();
    s.save_settings(&Settings::default()).unwrap();
    rusqlite::Connection::open(&p).unwrap()
        .execute("UPDATE settings SET json = '{\"theme\":\"dark\",\"listen_on_open\":true}'", []).unwrap();
    let old = s.load_settings().unwrap();
    assert_eq!(old, Settings { theme: "dark".into(), listen_when_shown: false, ..Default::default() });
    s.save_settings(&Settings { listen_when_shown: true, ..old }).unwrap();
    assert!(s.load_settings().unwrap().listen_when_shown);
}

#[test]
fn corrupt_file_is_kept() {
    let d = dir("bad");
    fs::write(d.join("s.db"), vec![7u8; 9000]).unwrap();
    let s = Store::open(d.join("s.db")).unwrap();
    assert!(s.notice().unwrap().contains("damaged"));
    s.put("preference", "a", "b").unwrap();
    let kept = fs::read_dir(&d).unwrap().flatten().find(|f| f.file_name().to_string_lossy().contains("corrupt")).unwrap();
    assert_eq!(fs::read(kept.path()).unwrap(), vec![7u8; 9000]);
    assert!(Store::open(d.join("s.db")).unwrap().notice().is_none());
}

#[test]
fn shared_between_threads() {
    let s = Arc::new(Store::open(dir("thr").join("s.db")).unwrap());
    let t: Vec<_> = (0..4).map(|n| { let s = s.clone(); std::thread::spawn(move || for i in 0..25 { s.put("preference", &format!("{n}-{i}"), "v").unwrap(); }) }).collect();
    t.into_iter().for_each(|t| t.join().unwrap());
    assert_eq!(s.list("preference").unwrap().len(), 100);
}
