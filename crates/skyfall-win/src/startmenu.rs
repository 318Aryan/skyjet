//! Opens an app as a person does: Windows key, its name, Enter. Whatever looks different from what is expected ends
//! without Enter, and the caller opens the app directly.
use crate::{input, uia::Uia, watch::UserInput, win};
use anyhow::Result;
use skyfall_core::{Gate, Halt, Permit};
use std::time::{Duration, Instant};
use windows::Win32::{Globalization::GetUserDefaultUILanguage, System::SystemServices::LANG_ENGLISH, UI::Input::KeyboardAndMouse::*};

/// From the Windows key to Enter.
const LIMIT: Duration = Duration::from_millis(1200);
/// For the whole name: quick, but to be seen.
const TYPING: Duration = Duration::from_millis(200);

pub trait Pc {
    /// Start or its search has the keyboard.
    fn in_start(&self) -> bool;
    fn modifiers_free(&self) -> bool;
    /// How many keys the person has pressed.
    fn keys(&self) -> u32;
    fn press(&self, key: VIRTUAL_KEY, permit: &Permit) -> Result<()>;
    fn put(&self, c: char, permit: &Permit) -> Result<()>;
    /// What Enter would open: automation id and name.
    fn best(&self) -> Option<(String, String)>;
}

pub struct Keyboard<'a> { pub uia: &'a Uia, pub person: &'a UserInput }
impl Pc for Keyboard<'_> {
    fn in_start(&self) -> bool { matches!(win::owner(win::foreground()).1.as_deref(), Some("startmenuexperiencehost" | "searchhost")) }
    fn modifiers_free(&self) -> bool { input::modifiers_free() }
    fn keys(&self) -> u32 { self.person.keys() }
    fn press(&self, key: VIRTUAL_KEY, permit: &Permit) -> Result<()> { input::press(key, permit) }
    fn put(&self, c: char, permit: &Permit) -> Result<()> { input::put(c, permit) }
    fn best(&self) -> Option<(String, String)> { self.uia.best_match(win::id(win::foreground())) }
}

/// Windows tells what kind of thing an entry is: `PPNotepad` and "Notepad, App, Press right to…" for the app, but `EPnotepad`
/// and "notepad, Web search, …" for the web, and a path for a file. Windows' own tools say "System". Both have to fit.
fn is_app((id, label): &(String, String), name: &str) -> bool {
    // Invisible marks enclose the letters that match what was typed.
    let plain = |s: &str| s.replace(['\u{e000}', '\u{e001}'], "");
    plain(id).strip_prefix("PP") == Some(name) && plain(label).trim().strip_prefix(name).is_some_and(|rest| rest.starts_with(", App,") || rest.starts_with(", System,"))
}

/// The kind of a result is a word in the language of Windows, and only the English one is known.
pub fn readable() -> bool { u32::from(unsafe { GetUserDefaultUILanguage() }) & 0x3FF == LANG_ENGLISH }

/// Whether Enter was pressed on that very app. If not, Start is closed again, unless the person is using it.
pub fn enter(pc: &impl Pc, name: &str, permit: &Permit) -> Result<bool> {
    permit.check()?;
    // Open already: the person is searching for something. Keys held: they are still talking, or typing.
    if pc.in_start() || !pc.modifiers_free() || name.contains(char::is_control) { return Ok(false); }
    let keys = pc.keys();
    let r = attempt(pc, name, keys, &permit.until_takeover(permit.takeovers()));
    let halt = r.as_ref().err().and_then(|e| e.downcast_ref::<Halt>()).copied();
    if !matches!(r, Ok(true)) && halt != Some(Halt::TakenOver) {
        // Also after a stop, whose permit allows no key any more. The first Esc may only empty the search box.
        let own = Gate::new().permit();
        for _ in 0..3 {
            if !crate::poll(Duration::from_secs(2), || !pc.in_start() || pc.modifiers_free()) || !pc.in_start() || pc.keys() != keys { break; }
            let _ = pc.press(VK_ESCAPE, &own);
            crate::poll(Duration::from_millis(250), || !pc.in_start());
        }
    }
    if halt == Some(Halt::Cancelled) { r } else { Ok(r.unwrap_or(false)) }
}

fn attempt(pc: &impl Pc, name: &str, keys: u32, permit: &Permit) -> Result<bool> {
    let begun = Instant::now();
    let mine = || pc.in_start() && pc.modifiers_free() && pc.keys() == keys;
    pc.press(VK_LWIN, permit)?;
    if !crate::poll(LIMIT, || permit.check().is_err() || pc.in_start()) { return Ok(false); }
    let gap = (TYPING / name.chars().count().max(1) as u32).min(Duration::from_millis(30));
    for c in name.chars() {
        permit.check()?;
        if !mine() { return Ok(false); }
        pc.put(c, permit)?;
        std::thread::sleep(gap);
    }
    let mut before = false;
    loop {
        let found = pc.best().is_some_and(|b| is_app(&b, name));
        permit.check()?;
        if !mine() || begun.elapsed() > LIMIT { return Ok(false); }
        // Seen twice, because the results may still be those for the letters before.
        if found && before { return pc.press(VK_RETURN, permit).map(|()| true); }
        before = found;
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::{Cell, RefCell}, sync::Arc};

    #[derive(Default)]
    struct Fake { gate: Arc<Gate>, open: Cell<bool>, stuck: bool, held: bool, person: Cell<u32>, sent: RefCell<String>, best: Option<(&'static str, &'static str)>, /** After "^Not". */ then: Option<fn(&Fake)> }
    impl Pc for Fake {
        fn in_start(&self) -> bool { self.open.get() }
        fn modifiers_free(&self) -> bool { !self.held }
        fn keys(&self) -> u32 { self.person.get() }
        fn press(&self, key: VIRTUAL_KEY, permit: &Permit) -> Result<()> {
            let c = match key { VK_LWIN => '^', VK_RETURN => '!', VK_ESCAPE => '~', _ => panic!("{key:?}") };
            self.put(c, permit)?;
            self.open.set(key == VK_LWIN && !self.stuck);
            Ok(())
        }
        fn put(&self, c: char, permit: &Permit) -> Result<()> {
            permit.check()?;
            self.sent.borrow_mut().push(c);
            if let Some(f) = self.then && *self.sent.borrow() == "^Not" { f(self); }
            Ok(())
        }
        fn best(&self) -> Option<(String, String)> { self.best.map(|(a, b)| (a.into(), b.into())) }
    }
    const APP: Option<(&str, &str)> = Some(("PP\u{e000}Notepad\u{e001}", " Notepad, App, Press right to view options"));
    /// What came of it, and the keys: ^ Windows, ! Enter, ~ Esc.
    fn run(f: &Fake) -> (Result<bool>, String) { let r = enter(f, "Notepad", &f.gate.permit()); (r, f.sent.take()) }

    #[test]
    fn enter_opens_only_that_very_app() {
        let (r, keys) = run(&Fake { best: APP, ..Default::default() });
        assert_eq!((r.unwrap(), keys.as_str()), (true, "^Notepad!"));
        assert!(is_app(&("PP\u{e000}Character Map\u{e001}".into(), " Character Map, System, Press right to view options".into()), "Character Map"));
        for (id, label) in [("EPnotepad", " notepad, Web search, Press right to switch preview"), ("PPNotepad++", " Notepad++, App, Press right to view options"), ("PPNotepad", " Notepad, System settings, x"),
            ("C:\\x\\Notepad.exe", " Notepad, Run command, x"), ("C:\\x\\Notepad, App,.txt", " Notepad, App,.txt, Text Document"), ("SWNotepad", " Notepad, See more search results, x"), ("PPNotepad", " Notepad, Editor, App, x"), ("", "")] {
            assert!(!is_app(&(id.into(), label.into()), "Notepad"), "{id} {label}");
        }
    }

    #[test]
    fn without_a_sure_match_start_closes_again() {
        for best in [None, Some(("EPnotepad", " notepad, Web search, x"))] {
            let t = Instant::now();
            let f = Fake { best, ..Default::default() };
            let (r, keys) = run(&f);
            assert_eq!((r.unwrap(), keys.as_str(), f.open.get()), (false, "^Notepad~", false));
            assert!(t.elapsed() < LIMIT + Duration::from_millis(400));
        }
        let (r, keys) = run(&Fake { stuck: true, ..Default::default() });
        assert_eq!((r.unwrap(), keys.as_str()), (false, "^"), "Start never came, so nothing is typed into what is in front");
        for f in [Fake { open: Cell::new(true), ..Default::default() }, Fake { held: true, ..Default::default() }] { let (r, keys) = run(&f); assert_eq!((r.unwrap(), keys.as_str()), (false, "")); }
    }

    #[test]
    fn stop_takeover_and_another_window_end_the_typing() {
        let run = |f: fn(&Fake)| { let f = Fake { best: APP, then: Some(f), ..Default::default() }; let (r, keys) = run(&f); (r.map_err(|e| e.downcast::<Halt>().unwrap()), keys, f.open.get()) };
        assert_eq!(run(|f| f.gate.cancel_all()), (Err(Halt::Cancelled), "^Not~".into(), false));
        assert_eq!(run(|f| f.gate.take_over()), (Ok(false), "^Not".into(), true), "Start belongs to the person now");
        assert_eq!(run(|f| f.person.set(1)), (Ok(false), "^Not".into(), true));
        assert_eq!(run(|f| f.open.set(false)), (Ok(false), "^Not".into(), false));
    }
}
