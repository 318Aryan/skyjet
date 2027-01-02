mod common;
use common::*;
use skyfall_brain::{Brain, Command, Input, Plan, Recent};
use skyfall_core::*;

fn plan(b: &Brain, text: &str, partial: bool) -> Plan {
    b.plan(&Input { text, alternatives: &[], partial, asr_confidence: 1.0, ctx: &desktop(), recent: &Recent::default() })
}
fn name(actions: &[Action]) -> String {
    let one = |a: &Action| signature(&Resolution::Act { actions: vec![a.clone()], confidence: 1.0, label: String::new(), early: false });
    actions.iter().map(one).collect::<Vec<_>>().join(";").replace(":chrome", ":fg")
}
fn names(commands: &[Command]) -> Vec<String> { commands.iter().map(|c| name(&c.actions)).collect() }

#[derive(Default)]
struct Score { rows: usize, right: usize, local: usize, wrong: usize, failures: Vec<String> }

/// `local`: the user got at least the first command without Claude. `wrong`: something ran that was not asked for.
fn score(rows: &str, does: impl Fn(&str) -> (Vec<String>, bool)) -> Score {
    let mut s = Score::default();
    for line in rows.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let mut cells = line.rsplit('\t');
        let (text, want) = (cells.next().unwrap(), cells.next().unwrap().replace(":chrome", ":fg"));
        let (did, rest) = does(text);
        let split = |w: &str| w.split(';').filter(|c| !matches!(*c, ">" | "-")).map(String::from).collect::<Vec<_>>();
        // A search address may contain neither "|" nor ";".
        let right = want.split('|').any(|w| split(w) == did && (did.is_empty() || rest == w.ends_with(">")));
        let wrong = !want.split('|').any(|w| split(w).starts_with(&did));
        s.rows += 1; s.right += right as usize; s.wrong += wrong as usize; s.local += (!did.is_empty() && !wrong) as usize;
        if !right { s.failures.push(format!("{} {text:?}: want {want}, got {}{}", if wrong { "WRONG" } else { "miss " }, did.join(";"), if rest { ";>" } else { "" })); }
    }
    s
}
fn report(what: &str, s: &Score) {
    println!("{what}: {} sentences, {} right ({:.0}%), {} at least started locally, {} wrong actions", s.rows, s.right, s.right as f64 * 100.0 / s.rows as f64, s.local, s.wrong);
}
fn both(name_: &str, rows: &str) -> [Score; 2] {
    let b = brain();
    let old = score(rows, |t| match say(&b, t) { Resolution::Act { actions, .. } => (actions.iter().map(|a| name(std::slice::from_ref(a))).collect(), false), _ => (Vec::new(), true) });
    let new = score(rows, |t| { let p = plan(&b, t, false); (names(&p.commands).iter().flat_map(|c| c.split(';').map(String::from).collect::<Vec<_>>()).collect(), p.rest.is_some()) });
    report(&format!("{name_} resolve"), &old);
    report(&format!("{name_} plan   "), &new);
    [old, new]
}

#[test]
fn plan_dev() {
    let [_, new] = both("dev", include_str!("plan_dev.tsv"));
    if std::env::var_os("DEV").is_some() { println!("{:#?}", new.failures); }
    assert!(new.wrong == 0 && new.right * 100 >= new.rows * 95, "{:#?}", new.failures);
}

/// Written by someone who had not seen the resolver. Reports only: HELDOUT=1 lists the failures, after tuning is over.
#[test]
fn plan_heldout() {
    let rows = include_str!("plan_heldout.tsv");
    let cats: std::collections::BTreeSet<&str> = rows.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split('\t').next()).collect();
    for c in cats { both(&format!("  {c}"), &rows.lines().filter(|l| l.split('\t').next() == Some(c)).collect::<Vec<_>>().join("\n")); }
    let [_, new] = both("heldout", rows);
    if std::env::var_os("HELDOUT").is_some() { println!("{:#?}", new.failures); }
}

/// The older sets hold one request per line, so whatever `plan` runs must be the start of what is expected.
#[test]
fn single_requests_agree() {
    let rows: String = include_str!("commands.tsv").lines().chain(include_str!("speech_dev.tsv").lines()).filter(|l| !l.starts_with('#') && !l.starts_with("heldout")).map(|l| {
        let [_, want, text] = l.split('\t').collect::<Vec<_>>()[..] else { panic!("{l}") };
        let local = want.split('|').any(|w| ["url:", "app:", "focus:", "min:", "max:", "close:", "left:", "right:", "restore:", "vol:", "light:", "media:", "key:", "type:", "files:", "path:", "convert:", "scroll:", "previous"].iter().any(|k| w.starts_with(k)));
        // Only a search address may contain "+".
        let want = if !local { "-".into() } else if want.contains('=') || want.starts_with("key:") || want.starts_with("type:") { want.into() } else { want.replace('+', ";") };
        format!("{want}\t{text}\n")
    }).collect();
    let [old, new] = both("older sets", &rows);
    if std::env::var_os("DEV").is_some() { println!("{:#?}\n{:#?}", old.failures, new.failures); }
    // "open gmail and write a mail" now opens Gmail first, which the old labels call "escalate".
    let wrong: Vec<_> = new.failures.iter().filter(|f| f.starts_with("WRONG") && !f.ends_with(";>") && !f.contains("\"open chrome and\"")).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// What is known after each word, with "!" for a command that may run now.
fn heard(b: &Brain, sentence: &str) -> Vec<Vec<String>> {
    let words: Vec<&str> = sentence.split(' ').collect();
    (1..=words.len()).map(|n| plan(b, &words[..n].join(" "), true).commands.iter().map(|c| format!("{}{}", name(&c.actions), if c.early && c.settled { "!" } else { "" })).collect()).collect()
}

/// (sentence, the word after which each command may run, 1-based; 0 = only at the end)
#[test]
fn commands_become_available_word_by_word() {
    let b = brain();
    for (sentence, at) in [
        ("open YouTube and search for lo-fi music", &[3, 0][..]),
        ("open YouTube and then open Notepad and type hello", &[3, 7, 0]),
        ("open YouTube", &[0]),
        ("open YouTube Music and play something", &[4]),
        ("volume 30 and play music", &[3, 0]),
        ("volume thirty five and play music", &[4, 0]),
        ("snap this left then open Chrome", &[4, 0]),
        ("open Chrome, close Notepad", &[3, 0]),
        ("open Chrome, no, Edge and mute", &[5, 0]),
        ("chrome kholo phir youtube kholo", &[3, 0]),
        ("notepad aur calculator kholo", &[0, 0]),
        ("search for salt and pepper then open notepad", &[7, 0]),
        ("pause the music", &[3]),
        ("set volume to 40 percent", &[5]),
        ("switch to notepad and close it", &[4, 0]),
        ("close notepad and open chrome", &[0, 0]),
        ("type hello and mute", &[]),
        ("open gmail and write a mail to rahul", &[3]),
        ("never open YouTube and close Chrome", &[]),
        ("how do I open YouTube and Chrome", &[]),
        ("if it rains then open YouTube and mute", &[]),
        ("tell Sam to open YouTube and mute", &[]),
        ("chrome mat kholo aur youtube mat kholo", &[]),
    ] {
        let steps = heard(&b, sentence);
        let first = |i: usize| steps.iter().position(|s| s.get(i).is_some_and(|c| c.ends_with('!'))).map_or(0, |n| n + 1);
        let last = plan(&b, sentence, false).commands.len();
        assert_eq!((0..last).map(first).collect::<Vec<_>>(), at, "{sentence}: {steps:#?}");
        // Whatever was free to run is still what the sentence means at its end.
        let end = names(&plan(&b, sentence, false).commands);
        for s in &steps { for (i, c) in s.iter().enumerate() { if let Some(c) = c.strip_suffix('!') { assert_eq!(end.get(i).map(String::as_str), Some(c), "{sentence}"); } } }
    }
}

/// Every labelled sentence, one word at a time: a command that may run early must be one the sentence asks for.
fn too_early(rows: &str) -> (usize, usize, Vec<usize>, Vec<String>) {
    let b = brain();
    let (mut sentences, mut started, mut words_before, mut bad) = (0, 0, Vec::new(), Vec::new());
    for line in rows.lines().filter(|l| !l.starts_with('#') && !l.starts_with("heldout\t") && !l.is_empty()) {
        let mut cells = line.rsplit('\t');
        let (text, want) = (cells.next().unwrap(), cells.next().unwrap().replace(":chrome", ":fg"));
        let steps = heard(&b, text);
        sentences += 1;
        if let Some(n) = steps.iter().position(|s| s.first().is_some_and(|c| c.ends_with('!'))) { started += 1; words_before.push(n + 1); }
        for (n, s) in steps.iter().enumerate() {
            let ran: Vec<&str> = s.iter().map_while(|c| c.strip_suffix('!')).collect();
            let asked = want.split('|').any(|w| { let w: Vec<&str> = w.split(';').collect(); ran.iter().enumerate().all(|(i, r)| w.get(i) == Some(r)) });
            if !ran.is_empty() && !asked { bad.push(format!("{text:?} after word {}: {ran:?}, want {want}", n + 1)); break; }
        }
    }
    (sentences, started, words_before, bad)
}

#[test]
fn nothing_wrong_runs_before_the_end() {
    let report = |what: &str, rows: &str| {
        let (n, started, mut words, bad) = too_early(rows);
        words.sort_unstable();
        println!("{what}: {n} sentences, {started} start before the end, first command after word {} (median), {} wrong early commands", words.get(words.len() / 2).unwrap_or(&0), bad.len());
        bad
    };
    let bad = report("dev", include_str!("plan_dev.tsv"));
    let held = report("heldout", include_str!("plan_heldout.tsv"));
    if std::env::var_os("HELDOUT").is_some() { println!("{held:#?}"); }
    // The user took these back after the connector, or added a condition: no partial can know.
    let known = ["open youtube and, no wait, open github", "open chrome and notepad if it is raining", "open chrome and never mind", "open chrome and notepad no wait calculator"];
    let bad: Vec<_> = bad.into_iter().filter(|b| !known.iter().any(|k| b.contains(k))).collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Recognisers write nonsense too. Half a word list in random order must never panic, and never close or type early.
#[test]
fn survives_word_salad() {
    let b = brain();
    let words: Vec<&str> = include_str!("plan_dev.tsv").lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.rsplit('\t').next()).flat_map(|t| t.split(' ')).chain(["and", "then", "no,", "aur", "phir", "kholo", "instead", "sorry", "and"].repeat(30)).collect();
    let mut seed = 7usize;
    let mut next = |n: usize| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) % n };
    for _ in 0..4000 {
        let text = (0..1 + next(9)).map(|_| words[next(words.len())]).collect::<Vec<_>>().join(" ");
        plan(&b, &text, false);
        for c in plan(&b, &text, true).commands { assert!(!c.early || !c.actions.iter().any(|a| matches!(a, Action::TypeText { .. } | Action::Window { op: WindowOp::Close, .. })), "{text}"); }
    }
}

#[test]
fn the_name_may_come_first() {
    let b = brain();
    for name in ["skyjet", "hey sky jet", "okay skyjet", "hey skyfall"] {
        assert_eq!(names(&plan(&b, &format!("{name} open youtube"), false).commands), names(&plan(&b, "open youtube", false).commands), "{name}");
    }
}
