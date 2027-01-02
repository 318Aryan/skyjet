//! Opens an app as a person does: Windows key, its name, Enter. Whatever looks different from what is expected ends
//! without Enter, and the caller opens the app directly.
use crate::{input, uia::Uia, watch::UserInput, win};
use anyhow::Result;
use skyfall_core::{Gate, Halt, Permit};
use std::time::{Duration, Instant};
use windows::Win32::{Globalization::GetUserDefaultUILanguage, System::SystemServices::LANG_ENGLISH, UI::Input::KeyboardAndMouse::*};

/// From the Windows key to a sure match.
const LIMIT: Duration = Duration::from_millis(1300);
/// For the whole name: quick, but to be seen.
const TYPING: Duration = Duration::from_millis(300);
/// How long the match is there to be seen before Enter.
const STAND: Duration = Duration::from_millis(450);

type Entry = (String, String, bool);

pub trait Pc {
    /// Start or its search has the keyboard.
    fn in_start(&self) -> bool;
    fn modifiers_free(&self) -> bool;
    /// How many keys the person has pressed.
    fn keys(&self) -> u32;
    fn press(&self, key: VIRTUAL_KEY, permit: &Permit) -> Result<()>;
    fn put(&self, c: char, permit: &Permit) -> Result<()>;
    /// What the search shows, in order: automation id, name, and whether Enter opens it.
    fn found(&self) -> Vec<Entry>;
}

pub struct Keyboard<'a> { pub uia: &'a Uia, pub person: &'a UserInput }
impl Pc for Keyboard<'_> {
    fn in_start(&self) -> bool { matches!(win::owner(win::foreground()).1.as_deref(), Some("startmenuexperiencehost" | "searchhost" | "searchapp")) }
    fn modifiers_free(&self) -> bool { input::modifiers_free() }
    fn keys(&self) -> u32 { self.person.keys() }
    fn press(&self, key: VIRTUAL_KEY, permit: &Permit) -> Result<()> { input::press(key, permit) }
    fn put(&self, c: char, permit: &Permit) -> Result<()> { input::put(c, permit) }
    fn found(&self) -> Vec<Entry> { self.uia.found(win::id(win::foreground())) }
}

/// Windows tells what kind of thing an entry is: `PPNotepad` and "Notepad, App, Press right to…" for the app, but `EPnotepad`
/// and "notepad, Web search, …" for the web, and a path for a file. Windows' own tools say "System". Both have to fit.
/// Invisible marks in the id enclose what was searched for. All of the name has to be inside: entries for its first
/// letters come sooner, and what Enter opens can still change after them.
fn is_app((id, label, _): &Entry, name: &str) -> bool {
    let (mut inside, mut whole, mut plain) = (false, true, String::new());
    for c in id.chars() { match c { '\u{e000}' => inside = true, '\u{e001}' => inside = false, c => { whole &= inside || !c.is_alphanumeric() || plain.len() < 2; plain.push(c); } } }
    whole && plain.strip_prefix("PP") == Some(name) && label.trim().strip_prefix(name).is_some_and(|rest| rest.starts_with(", App,") || rest.starts_with(", System,"))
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

/// Between two characters. Short names do not crawl.
fn gap(name: &str) -> Duration { (TYPING / name.chars().count().max(1) as u32).min(Duration::from_millis(60)) }

fn attempt(pc: &impl Pc, name: &str, keys: u32, permit: &Permit) -> Result<bool> {
    let begun = Instant::now();
    let mine = || pc.in_start() && pc.modifiers_free() && pc.keys() == keys;
    pc.press(VK_LWIN, permit)?;
    if !crate::poll(LIMIT, || permit.check().is_err() || pc.in_start()) { return Ok(false); }
    for c in name.chars() {
        permit.check()?;
        if !mine() { return Ok(false); }
        pc.put(c, permit)?;
        std::thread::sleep(gap(name));
    }
    let (mut sure, mut left) = (None::<Instant>, None);
    loop {
        let found = pc.found();
        let is = |i: usize| found.get(i).is_some_and(|e| is_app(e, name));
        let mut chosen = (0..found.len()).filter(|i| found[*i].2);
        let at = chosen.next().filter(|_| chosen.next().is_none());
        permit.check()?;
        if !mine() || sure.is_none() && begun.elapsed() > LIMIT { return Ok(false); }
        match at {
            // All the time and again at the end, because more results may still push in.
            Some(i) if is(i) => if sure.get_or_insert_with(Instant::now).elapsed() >= STAND { return pc.press(VK_RETURN, permit).map(|()| true); },
            // "Notepad" is also a command, which Windows puts above the app, with a heading in between. One step at a time.
            Some(i) if (i + 1..i + 4).any(is) => { sure = None; if left.replace(i) != Some(i) { pc.press(VK_DOWN, permit)?; } }
            _ => sure = None,
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::{Cell, RefCell}, sync::Arc};

    #[derive(Default)]
    struct Fake { gate: Arc<Gate>, open: Cell<bool>, stuck: bool, held: bool, person: Cell<u32>, sent: RefCell<String>, found: Vec<(&'static str, &'static str)>, at: Cell<usize>, looks: Cell<u32>, /** After "^Not". */ then: Option<fn(&Fake)>, /** While the match stands. */ late: Option<fn(&Fake)> }
    impl Pc for Fake {
        fn in_start(&self) -> bool { self.open.get() }
        fn modifiers_free(&self) -> bool { !self.held }
        fn keys(&self) -> u32 { self.person.get() }
        fn press(&self, key: VIRTUAL_KEY, permit: &Permit) -> Result<()> {
            let c = match key { VK_LWIN => '^', VK_RETURN => '!', VK_ESCAPE => '~', VK_DOWN => 'v', _ => panic!("{key:?}") };
            self.put(c, permit)?;
            if key == VK_DOWN { self.at.set(self.at.get() + 1); } else { self.open.set(key == VK_LWIN && !self.stuck); }
            Ok(())
        }
        fn put(&self, c: char, permit: &Permit) -> Result<()> {
            permit.check()?;
            self.sent.borrow_mut().push(c);
            if let Some(f) = self.then && *self.sent.borrow() == "^Not" { f(self); }
            Ok(())
        }
        fn found(&self) -> Vec<Entry> {
            self.looks.set(self.looks.get() + 1);
            if let Some(f) = self.late && self.looks.get() == 3 { f(self); }
            self.found.iter().enumerate().map(|(i, (a, b))| (a.to_string(), b.to_string(), i == self.at.get())).collect()
        }
    }
    const APP: (&str, &str) = ("PP\u{e000}Notepad\u{e001}", " Notepad, App, Press right to view options");
    const COMMAND: (&str, &str) = ("C:\\x\\Notepad.exe", " Notepad, Run command, Press right to switch preview");
    const WEB: (&str, &str) = ("EP\u{e000}notepad\u{e001}", " notepad, Web search, Press right to switch preview");
    /// What came of it, and the keys: ^ Windows, ! Enter, ~ Esc.
    fn run(f: &Fake) -> (Result<bool>, String) { let r = enter(f, "Notepad", &f.gate.permit()); (r, f.sent.take()) }

    #[test]
    fn enter_opens_only_that_very_app() {
        let t = Instant::now();
        let (r, keys) = run(&Fake { found: vec![APP, WEB], ..Default::default() });
        assert_eq!((r.unwrap(), keys.as_str()), (true, "^Notepad!"));
        assert!(t.elapsed() >= STAND + gap("Notepad") * 7, "too quick to follow");
        assert_eq!((gap("Notepad") * 7 > TYPING * 9 / 10, gap("VLC"), gap("")), (true, Duration::from_millis(60), Duration::from_millis(60)));
        let (r, keys) = run(&Fake { found: vec![COMMAND, APP, WEB], ..Default::default() });
        assert_eq!((r.unwrap(), keys.as_str()), (true, "^Notepadv!"));
        let (r, keys) = run(&Fake { found: vec![COMMAND, ("gr", "Apps"), APP], ..Default::default() });
        assert_eq!((r.unwrap(), keys.as_str()), (true, "^Notepadvv!"));
        assert!(is_app(&("PP\u{e000}Character Map\u{e001}".into(), " Character Map, System, Press right to view options".into(), true), "Character Map"));
        for (id, label) in [WEB, COMMAND, ("PP\u{e000}Notepad\u{e001}++", " Notepad++, App, x"), ("PP\u{e000}Notepad\u{e001}", " Notepad, System settings, x"), ("PP\u{e000}Note\u{e001}pad", APP.1), ("PPNotepad", APP.1),
            ("C:\\x\\Notepad, App,.txt", " Notepad, App,.txt, Text Document"), ("SW", " Notepad, See more search results, x"), (APP.0, " Notepad, Editor, App, x"), ("", "")] {
            assert!(!is_app(&(id.into(), label.into(), true), "Notepad"), "{id} {label}");
        }
    }

    #[test]
    fn without_a_sure_match_start_closes_again() {
        for found in [vec![], vec![WEB], vec![WEB, WEB, WEB, WEB, APP], vec![("PP\u{e000}Note\u{e001}pad", APP.1)]] {
            let t = Instant::now();
            let f = Fake { found, ..Default::default() };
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
        let run = |f: fn(&Fake)| { let f = Fake { found: vec![APP, WEB], then: Some(f), ..Default::default() }; let (r, keys) = run(&f); (r.map_err(|e| e.downcast::<Halt>().unwrap()), keys, f.open.get()) };
        assert_eq!(run(|f| f.gate.cancel_all()), (Err(Halt::Cancelled), "^Not~".into(), false));
        assert_eq!(run(|f| f.gate.take_over()), (Ok(false), "^Not".into(), true), "Start belongs to the person now");
        assert_eq!(run(|f| f.person.set(1)), (Ok(false), "^Not".into(), true));
        assert_eq!(run(|f| f.open.set(false)), (Ok(false), "^Not".into(), false));
    }

    #[test]
    fn what_happens_while_the_match_stands_still_counts() {
        let run = |f: fn(&Fake)| { let f = Fake { found: vec![APP, WEB], late: Some(f), ..Default::default() }; let (r, keys) = run(&f); (r.map_err(|e| e.downcast::<Halt>().unwrap()), keys, f.open.get()) };
        assert_eq!(run(|f| f.at.set(1)), (Ok(false), "^Notepad~".into(), false), "something else is chosen now");
        assert_eq!(run(|f| f.gate.cancel_all()), (Err(Halt::Cancelled), "^Notepad~".into(), false));
        assert_eq!(run(|f| f.gate.take_over()), (Ok(false), "^Notepad".into(), true));
        assert_eq!(run(|f| f.person.set(1)), (Ok(false), "^Notepad".into(), true));
        assert_eq!(run(|f| f.open.set(false)), (Ok(false), "^Notepad".into(), false));
    }
}
