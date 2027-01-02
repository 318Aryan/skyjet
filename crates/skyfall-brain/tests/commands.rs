mod common;
use common::*;
use skyfall_brain::{Input, Recent};
use skyfall_core::*;

/// Returns (accuracy, wrong-action rate, failures). A wrong action is any local action other than the expected one.
fn score(split: &str) -> (f64, f64, Vec<String>) {
    let b = brain();
    let (mut n, mut right, mut wrong, mut out) = (0, 0, 0, Vec::new());
    for line in include_str!("commands.tsv").lines().filter(|l| !l.starts_with('#')) {
        let [s, want, text] = line.split('\t').collect::<Vec<_>>()[..] else { panic!("bad row {line:?}") };
        if s != split { continue; }
        let want = want.replace("min:chrome", "min:fg").replace("max:chrome", "max:fg").replace("close:chrome", "close:fg").replace("left:chrome", "left:fg").replace("right:chrome", "right:fg");
        let got = signature(&say(&b, text));
        n += 1;
        if got == want || want == "-" && !acts(&got) { right += 1; continue; }
        if acts(&got) { wrong += 1; }
        out.push(format!("{} {text:?}: want {want}, got {got}", if acts(&got) { "WRONG" } else { "miss " }));
    }
    let pct = |k: usize| k as f64 * 100.0 / n.max(1) as f64;
    println!("{split}: {n} utterances, accuracy {:.1}%, wrong actions {wrong} ({:.1}%)", pct(right), pct(wrong));
    (pct(right), pct(wrong), out)
}

#[test]
fn dev_half() {
    let (accuracy, wrong, failures) = score("dev");
    assert!(accuracy >= 98.0 && wrong == 0.0, "{failures:#?}");
}

/// Reports without details, so that nobody tunes on it by accident. HELDOUT=1 lists the failures.
#[test]
fn heldout_half() {
    let (_, _, failures) = score("heldout");
    if std::env::var_os("HELDOUT").is_some() { println!("{failures:#?}"); }
}

/// Imperfect speech, per category: right, wrong actions, total. Failures are only returned.
fn speech(rows: &str) -> (Vec<(String, [usize; 3])>, Vec<String>) {
    let b = brain();
    let (mut by, mut out): (Vec<(String, [usize; 3])>, _) = (Vec::new(), Vec::new());
    for line in rows.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let [cat, want, text] = line.split('\t').collect::<Vec<_>>()[..] else { panic!("bad row {line:?}") };
        let got = signature(&say(&b, text));
        let ok = want.replace(":chrome", ":fg").split('|').any(|w| w == got.replace(":chrome", ":fg") || w == "-" && !acts(&got));
        let at = by.iter().position(|c| c.0 == cat).unwrap_or_else(|| { by.push((cat.into(), [0; 3])); by.len() - 1 });
        let n = &mut by[at].1;
        n[0] += ok as usize; n[1] += (!ok && acts(&got)) as usize; n[2] += 1;
        if !ok { out.push(format!("{} [{cat}] {text:?}: want {want}, got {got}", if acts(&got) { "WRONG" } else { "miss " })); }
    }
    for (cat, [right, wrong, n]) in &by { println!("  {cat:9} {right:3}/{n:3} right, {wrong} wrong actions"); }
    (by, out)
}

#[test]
fn speech_dev() {
    let (by, failures) = speech(include_str!("speech_dev.tsv"));
    if std::env::var_os("DEV").is_some() { println!("{failures:#?}"); }
    let sum = |i: usize| by.iter().map(|c| c.1[i]).sum::<usize>();
    assert!(sum(0) * 100 >= sum(2) * 95 && sum(1) == 0, "{failures:#?}");
}

/// Written blind by someone who had not seen the resolver. Reports only: HELDOUT=1 lists the failures, after tuning is over.
#[test]
fn speech_heldout() {
    let (_, failures) = speech(include_str!("speech_heldout.tsv"));
    if std::env::var_os("HELDOUT").is_some() { println!("{failures:#?}"); }
}

fn early(text: &str) -> bool { matches!(hear(&brain(), text, true, &Recent::default()), Resolution::Act { early: true, .. }) }

#[test]
fn early_only_when_nothing_can_contradict_it() {
    for t in ["open gmail", "open spotify", "next song", "pause the music"] { assert!(early(t), "{t}"); }
    for t in ["open", "open google", "open youtube", "volume to fifty", "close notepad", "close", "type hello", "open github dot co", "open gmail and open spotify", "search for cats", "open gmail and", "mute", "scroll down"] {
        assert!(!early(t), "{t}");
    }
    let b = brain();
    let p = |t| hear(&b, t, true, &Recent::default());
    assert_eq!(p("stop"), Resolution::Control { control: Control::Stop });
    assert_eq!(p("yes"), Resolution::Nothing, "approval must wait for the whole sentence");
}

#[test]
fn completeness() {
    let b = brain();
    for t in ["open gmail", "scroll down", "mute", "stop", "volume to fifty percent", "next tab", "close notepad", "undo",
        "open notepad and turn the volume down", "close this window", "take a screenshot", "go to the next tab", "chrome kholo", "ruko"] { assert!(b.is_complete(t), "{t}"); }
    for t in ["", "open", "open google", "type hello", "search for", "search for cats", "volume to fifty", "open gmail and", "close", "write a mail to rahul",
        "open notepad and search for cats", "open notepad and turn the volume to fifty", "open notepad and open google", "youtube pe lofi chalao"] { assert!(!b.is_complete(t), "{t}"); }
}

#[test]
fn recent_context() {
    let b = brain();
    let vol = |op| vec![Action::Volume { op }];
    let after = |steps: &[Vec<Action>], text: &str| {
        let mut r = Recent::default();
        for s in steps { r.push("Step".into(), s.clone()); }
        hear(&b, text, false, &r)
    };
    let first = |r: Resolution| match r { Resolution::Act { actions, .. } => actions[0].clone(), r => panic!("{r:?}") };
    use VolumeOp::*;
    assert_eq!(first(after(&[vol(Down(10))], "a little more")), Action::Volume { op: Down(5) });
    assert_eq!(first(after(&[vol(Up(10))], "again")), Action::Volume { op: Up(10) });
    assert_eq!(first(after(&[vol(Set(40)), vec![Action::PreviousWindow], vol(Set(90))], "undo that volume change")), Action::Volume { op: Set(40) });
    assert_eq!(first(after(&[vol(Down(10))], "undo that")), Action::Volume { op: Up(10) });
    assert!(matches!(after(&[vol(Set(90))], "undo that volume change"), Resolution::Clarify { .. }));
    assert_eq!(first(after(&[vol(Up(10))], "go back to the previous thing")), Action::PreviousWindow);
    assert_eq!(first(after(&[vec![Action::FocusWindow { hwnd: 2, title: String::new() }]], "the other one")), Action::PreviousWindow);
    for risky in [Action::TypeText { text: "x".into() }, Action::Window { op: WindowOp::Close, hwnd: Some(2) }] {
        assert!(!acts(&signature(&after(&[vec![risky]], "again"))));
    }
    assert!(!acts(&signature(&after(&[], "again"))));
}

#[test]
fn taking_back_and_repeating() {
    let b = brain();
    let key = |k: &str| Action::Hotkey { keys: k.split('+').map(String::from).collect() };
    let after = |a: Action, text: &str| { let mut r = Recent::default(); r.push("Step".into(), vec![a]); signature(&hear(&b, text, false, &r)) };
    let url = Action::OpenUrl { url: "https://example.com".into() };
    let focus = Action::FocusWindow { hwnd: 2, title: String::new() };
    let up = Action::Scroll { x: 0, y: 0, dx: 0, dy: -5 };
    for (last, text, want) in [
        (url.clone(), "go back", "key:alt+left"), (url.clone(), "undo that", "key:alt+left"), (url, "no, I don't like that", "key:alt+left"),
        (focus.clone(), "go back", "previous"), (focus, "no I don't like that", "previous"),
        (Action::Volume { op: VolumeOp::Up(10) }, "no I don't like that", "vol:down"), (Action::TypeText { text: "x".into() }, "undo that", "key:ctrl+z"),
        (Action::Window { op: WindowOp::Minimize, hwnd: Some(2) }, "undo that", "restore:notepad"), (key("ctrl+w"), "undo that", "key:ctrl+shift+t"),
        (Action::Window { op: WindowOp::Close, hwnd: Some(2) }, "no I don't like that", "escalate"), (Action::DeletePath { path: "x".into(), permanent: false }, "no I don't like that", "escalate"),
        (up.clone(), "keep scrolling", "scroll:up"), (up.clone(), "more", "scroll:up"), (up, "again", "scroll:up"),
        (key("ctrl+tab"), "more", "key:ctrl+tab"), (Action::Media { op: MediaOp::Next }, "again", "media:next"),
    ] { assert_eq!(after(last.clone(), text), want, "{last:?} {text}"); }
    // One word is one press, but only in the middle of steering with the arrow keys.
    for (text, want) in [("left", "key:left"), ("right", "key:right"), ("Up.", "key:up"), ("move left", "key:left"), ("jump", "key:space"), ("again", "key:down")] { assert_eq!(after(key("down"), text), want, "{text}"); }
    assert_eq!(after(key("space"), "right"), "key:right");
    for last in [key("enter"), key("ctrl+left")] { assert!(!acts(&after(last, "left"))); }
    assert!(!acts(&signature(&say(&b, "left"))) && !acts(&signature(&say(&b, "right"))) && !acts(&signature(&say(&b, "jump"))));
    assert_eq!(signature(&say(&b, "undo that")), "key:ctrl+z");
    assert!(!acts(&signature(&say(&b, "I don't like that"))), "a remark");
}

#[test]
fn escalation_keeps_the_whole_corrected_request() {
    let b = brain();
    let text = |t| match say(&b, t) { Resolution::Escalate { text } => text, r => panic!("{t}: {r:?}") };
    assert_eq!(text("um open gmail and write a mail to Rahul about the launch"), "open gmail and write a mail to Rahul about the launch");
    assert_eq!(text("summarize the flip pee campaign"), "summarize the Flipi campaign");
    let mut m = memory();
    m.websites.clear();
    let mut bare = skyfall_brain::Brain::new(&m);
    bare.set_apps(&entries(APPS));
    assert_eq!(say(&bare, "open flip pee dashboard"), Resolution::Escalate { text: "open Flipi dashboard".into() });
}

#[test]
fn every_offered_option_resolves() {
    let b = brain();
    let mut ctx = desktop();
    ctx.windows.push(window(8, "notepad", "delete and send notes.txt - Notepad"));
    let run = |text: &str, conf| b.resolve(&Input { text, alternatives: &[], partial: false, asr_confidence: conf, ctx: &ctx, recent: &Recent::default() });
    for (t, conf) in [("open adobe", 1.0), ("close notepad", 1.0), ("close", 1.0), ("close slack", 0.3), ("open mail", 1.0), ("volume 500", 1.0), ("close youtube", 1.0), ("yes", 0.3)] {
        let Resolution::Clarify { options, .. } = run(t, conf) else { panic!("{t}: {:?}", run(t, conf)) };
        assert!(!options.is_empty());
        for o in options { assert!(acts(&signature_any(&run(&o, 1.0))), "{t} -> {o}: {:?}", run(&o, 1.0)); }
    }
}
fn signature_any(r: &Resolution) -> String { match r { Resolution::Act { .. } => "act".into(), r => signature(r) } }

#[test]
fn alternatives_help_only_when_safe() {
    let b = brain();
    let with = |text: &str, alts: &[&str]| {
        let alternatives: Vec<String> = alts.iter().map(|a| a.to_string()).collect();
        signature(&b.resolve(&Input { text, alternatives: &alternatives, partial: false, asr_confidence: 0.8, ctx: &desktop(), recent: &Recent::default() }))
    };
    assert_eq!(with("hope in no shun", &["open notion"]), "app:notion");
    assert_eq!(with("flows no pad", &["close notepad"]), "escalate");
    assert_eq!(with("open blah", &["open slack", "open steam"]), "escalate");
    assert_eq!(with("delete the file", &["open notion"]), "escalate");
    // The Hindi model's reading, with the English-only model's as the alternative.
    assert_eq!(with("फलाना खोलो", &["Chrome Colo"]), "app:google chrome");
    for hindi in ["उसने क्रोम खोला", "क्रोम मत खोलो", "क्रोम डिलीट करो", "क्रोम कैसे खोलो"] { assert_eq!(with(hindi, &["Chrome Colo"]), "escalate", "{hindi}"); }
}

/// A guessed word may never close something, run before the sentence ends, or pass for ordinary talk.
#[test]
fn guesses_stay_harmless() {
    let b = brain();
    for t in ["close this windo", "close this tap", "Notepad band Caro"] { assert_eq!(signature(&say(&b, t)), "clarify", "{t}"); }
    assert_eq!(signature(&say(&b, "paws the music")), "media:pause");
    assert!(!early("paws the music"));
    // Ordinary fragments that sound like commands: the first version of the matching acted on these.
    for t in ["this means that", "that means", "be used", "passed to the", "under the", "the amount", "to python", "quite a", "skip to", "it reloads"] { assert!(!acts(&signature(&say(&b, t))), "{t}"); }
}

/// For the search field of the page in front, which the browser extension finds.
#[test]
fn a_plain_search_on_an_unknown_site_says_what_to_type_there() {
    let b = brain();
    let on = |address: &str, text: &str| b.page_search(text, &DesktopContext { windows: vec![window(1, "chrome", "Home - Canva - Google Chrome")] }, address);
    let canva = "https://www.canva.com/design/x";
    for text in ["search mr beast", "search for mr beast", "yaha se mr beast search karo", "mr beast search karo", "search mr beast in canva search", "search for mr beast in the canva search bar", "search mr beast in canva", "search canva for mr beast",
        "search for mr beast in the search bar", "search mr beast on this site", "canva par mr beast search karo", "find mr beast on canva"] { assert_eq!(on(canva, text).as_deref(), Some("mr beast"), "{text}"); }
    // Another site, the web, a new tab, more than a search, or something only the AI can see.
    for text in ["search mr beast in myntra", "search myntra for mr beast", "search mr beast on youtube", "google mr beast", "search the web for mr beast", "search mr beast in a new tab", "search for mr beast and open the first one", "search for cats, click the first one",
        "search for this", "search on etsy for rings", "search rings on some shop", "play mr beast on canva", "open canva", "type mr beast", "how do i search", "search"] { assert_eq!(on(canva, text), None, "{text}"); }
    assert_eq!(on("https://www.myntra.com/", "search mr beast in canva search"), None, "Canva is not in front");
    assert_eq!(on("https://shop.example/", "search hotels in paris").as_deref(), Some("hotels in paris"));
    assert_eq!(on("https://shop.example/", "search Red Shoes").as_deref(), Some("Red Shoes"));
    for (name, address, yes) in [("gmail", "https://mail.google.com/mail/u/0/#inbox", true), ("my gmail", "mail.google.com", true), ("canva", "canva.com", true), ("chess dot com", "https://www.chess.com/home", true), ("book my show", "https://in.bookmyshow.com/", true),
        ("canva", "https://example.com/canva", false), ("com", "https://www.canva.com", false), ("", "https://www.canva.com", false), ("canva", "", false), ("google docs", "https://drive.google.com", false)] { assert_eq!(skyfall_brain::is_site(name, address), yes, "{name} {address}"); }
}

#[test]
fn dictation_is_literal_and_case_survives() {
    let b = brain();
    assert_eq!(signature(&say(&b, "please type Sorry, I'm late. No wait")), "type:Sorry, I'm late. No wait");
    assert_eq!(signature(&say(&b, "TYPE HELLO WORLD")), "type:hello world");
    assert_eq!(signature(&say(&b, "type नमस्ते दोस्त")), "type:नमस्ते दोस्त");
    assert_eq!(say(&b, "राहुल को मैसेज भेजो"), Resolution::Escalate { text: "राहुल को मैसेज भेजो".into() });
}

/// Which site is in front decides where a search goes, unless the words say it.
#[test]
fn a_search_stays_on_the_site_in_front() {
    let b = brain();
    let on = |title: &str, text: &str| signature(&b.resolve(&Input { text, alternatives: &[], partial: false, asr_confidence: 1.0, recent: &Recent::default(),
        ctx: &DesktopContext { windows: vec![window(1, "chrome", title)] } }));
    let plan = |title: &str, text: &str| b.plan(&Input { text, alternatives: &[], partial: false, asr_confidence: 1.0, recent: &Recent::default(),
        ctx: &DesktopContext { windows: vec![window(1, "chrome", title)] } }).commands.into_iter().map(|c| c.actions).collect::<Vec<_>>().concat();
    let youtube = "url:youtube.com/results?search_query=mr+beast";
    let google = "url:google.com/search?q=mr+beast";
    for text in ["yaha se mr beast search karo", "yahan se mr beast search karo", "yaha par mr beast search karo", "yahan mr beast search karo", "isme mr beast search karo", "mr beast yaha search karo", "isi tab mein mr beast search karo",
        "mr beast search karo", "search for mr beast", "search mr beast here", "search for mr beast on this site", "search for mr beast in the same tab", "yahan se mr beast dhoondo"] {
        for title in ["YouTube - Google Chrome", "(3) cats - YouTube - Google Chrome", "YouTube and 3 more pages - Personal - Microsoft Edge"] { assert_eq!(on(title, text), youtube, "{text:?} on {title:?}"); }
        assert_eq!(plan("YouTube - Google Chrome", text), [Action::OpenUrl { url: "https://www.youtube.com/results?search_query=mr+beast".into() }], "{text:?}");
    }
    for text in ["google mr beast", "search the web for mr beast", "search for mr beast on google", "google par mr beast search karo", "mr beast google karo", "mr beast ko google karo", "google karo mr beast", "mr beast google pe search karo"] { assert_eq!(on("YouTube - Google Chrome", text), google, "{text:?}"); }
    assert_eq!(on("YouTube - Google Chrome", "search for mr beast in a new tab"), format!("key:ctrl+t+{youtube}"));
    assert_eq!(on("YouTube - Google Chrome", "naye tab mein mr beast search karo"), format!("key:ctrl+t+{youtube}"));
    for text in ["open google in a new tab", "naye tab mein google kholo", "google naye tab mein kholo"] { assert_eq!(on("YouTube - Google Chrome", text), "key:ctrl+t+url:google.com", "{text}"); }
    let elsewhere = b.plan(&Input { text: "open google in a new tab", alternatives: &[], partial: false, asr_confidence: 1.0, recent: &Recent::default(), ctx: &DesktopContext { windows: vec![window(1, "notepad", "Untitled")] } }).commands.remove(0).actions;
    assert_eq!(elsewhere, [Action::OpenUrl { url: "https://www.google.com#".into() }], "not the tab that is open already");
    let fresh = b.plan(&Input { text: "search for mr beast in a new tab", alternatives: &[], partial: false, asr_confidence: 1.0, recent: &Recent::default(), ctx: &DesktopContext { windows: vec![window(1, "notepad", "Untitled")] } }).commands.remove(0).actions;
    assert_eq!(fresh, [Action::OpenUrl { url: "https://www.google.com/search?q=mr+beast#".into() }], "not a tab with other results");
    assert_eq!(on("YouTube - Google Chrome", "search for wish you were here"), "url:youtube.com/results?search_query=wish+you+were+here");
    assert_eq!(on("YouTube - Google Chrome", "ek naye tab mein mr beast search karo"), format!("key:ctrl+t+{youtube}"));
    for (text, query) in [("iphone price india me search karo", "iphone+price+india+me"), ("search for google pixel 9", "google+pixel+9"), ("search for how to open links in a new tab", "how+to+open+links+in+a+new+tab"), ("is site par cats search karo", "cats")] {
        assert_eq!(on("YouTube - Google Chrome", text), format!("url:youtube.com/results?search_query={query}"), "{text:?}");
    }
    assert!(on("YouTube - Google Chrome", "search for the budget file").starts_with("files:"));
    assert_eq!(on("YouTube - Office - Microsoft Edge", "search for mr beast"), "escalate", "only Edge names the profile");
    let two = plan("YouTube - Google Chrome", "search youtube for cats and then search youtube for dogs");
    assert!(matches!(two.as_slice(), [Action::OpenUrl { url: a }, Action::Hotkey { keys }, Action::OpenUrl { url: b }] if a.ends_with("=cats") && b.ends_with("=dogs") && keys.join("+") == "ctrl+t"), "{two:?}");
    assert!(!plan("YouTube - Google Chrome", "next tab and search for cats").iter().any(|a| matches!(a, Action::OpenUrl { .. })));
    // The title of a page may only mention a site.
    assert_eq!(on("YouTube explained - Some Blog - Google Chrome", "search for mr beast"), "escalate");
    for title in ["New Tab - Google Chrome", "Google - Google Chrome", "Google Chrome", "New tab and 2 more pages - Personal - Microsoft Edge", "cats - Google Search - Google Chrome"] { assert_eq!(on(title, "search for mr beast"), google, "{title:?}"); }
    // Only the AI can use the search field of a site we do not know.
    for text in ["yaha se mr beast search karo", "search mr beast", "search mr beast in canva search", "search for mr beast in the canva search bar", "search mr beast in canva", "search canva for mr beast", "search for mr beast in the search bar"] {
        for title in ["Some Shop - Google Chrome", "Home - Canva - Google Chrome"] { assert_eq!(on(title, text), "escalate", "{text:?} on {title:?}"); }
    }
    assert_eq!(on("Home - Canva - Google Chrome", "google mr beast"), google);
    assert_eq!(on("Home - Canva - Google Chrome", "search for mr beast in youtube search"), youtube);
}

#[test]
fn a_site_that_chrome_put_into_the_start_menu_is_still_the_site() {
    let mut b = skyfall_brain::Brain::new(&skyfall_brain::MemorySnapshot::default());
    let app = |id: &str, name: &str| skyfall_core::AppEntry { id: id.into(), name: name.into(), ..Default::default() };
    b.set_apps(&[app("Chrome._crx_agimnk", "YouTube"), app("Chrome._crx_kinpkb", "My Own Tool"), app("Spotify.exe", "Spotify")]);
    assert_eq!(say(&b, "open youtube"), say(&brain(), "open youtube"));
    assert!(matches!(say(&b, "open my own tool"), Resolution::Act { actions, .. } if matches!(actions[..], [Action::LaunchApp { .. }])));
}

/// Found by the thousand live tests.
#[test]
fn settings_pages_and_paint_are_found() {
    let mut b = skyfall_brain::Brain::new(&skyfall_brain::MemorySnapshot::default());
    let app = |id: &str, names: &[&str]| skyfall_core::AppEntry { id: id.into(), name: names[0].into(), aliases: names[1..].iter().map(|n| n.to_string()).collect() };
    b.set_apps(&[app("set", &["Settings"]), app("wsl", &["WSL Settings"]), app("calc", &["Calculator"]), app("ms-settings:bluetooth", &["Bluetooth settings"]), app("ms-settings:network-wifi", &["WiFi settings", "wi fi settings"]),
        app("ms-settings:mousetouchpad", &["Mouse settings", "settings for the mouse"]), app("ms-settings:sound", &["Sound settings"]), app("bin", &["Recycle Bin", "trash"])]);
    for (said, id) in [("open wifi settings", "ms-settings:network-wifi"), ("bluetooth settings kholo", "ms-settings:bluetooth"), ("open the settings for the mouse", "ms-settings:mousetouchpad"), ("sound settings", "ms-settings:sound"),
        ("open recycle bin", "bin"), ("open settings", "set"), ("ek baar calculator khol do na", "calc")] {
        assert!(matches!(say(&b, said), Resolution::Act { actions, .. } if matches!(&actions[..], [Action::LaunchApp { app_id, .. }] if app_id == id)), "{said}: {:?}", say(&b, said));
    }
}

#[test]
fn the_player_of_youtube_is_operated_at_once() {
    let b = brain();
    let on = |title: &str, said: &str| {
        let ctx = DesktopContext { windows: vec![window(1, "chrome", title)] };
        match b.resolve(&Input { text: said, alternatives: &[], partial: false, asr_confidence: 1.0, ctx: &ctx, recent: &Recent::default() }) { Resolution::Act { actions, .. } => match &actions[..] { [Action::Hotkey { keys }] => keys.join("+"), other => format!("{other:?}") }, other => format!("{other:?}") }
    };
    let (video, page) = ("How Pencils Are Made - YouTube - Google Chrome", "India - Wikipedia - Google Chrome");
    for (said, key) in [("full screen karo", "f"), ("video bada karo", "f"), ("exit full screen", "escape"), ("thoda aage karo", "l"), ("skip 10 seconds", "l"), ("go back 10 seconds", "j")] { assert_eq!(on(video, said), key, "{said}"); }
    assert_eq!(on(page, "full screen"), "f11");
    assert!(on(page, "skip 10 seconds").starts_with("Escalate"));
    assert_eq!(on(page, "make the text bigger"), "ctrl+plus");
}

#[test]
fn where_to_type_is_not_typed() {
    for said in ["type Name in the first cell and Marks in the second", "type My Holiday as the title", "type 500 in cell B2"] { assert!(matches!(say(&brain(), said), Resolution::Escalate { .. }), "{said}"); }
    for (said, text) in [("type 500 here", "500"), ("type I am here", "I am here")] { assert!(matches!(say(&brain(), said), Resolution::Act { actions, .. } if actions == [Action::TypeText { text: text.into() }]), "{said}"); }
    for said in ["type see you in the morning", "type as soon as possible"] { assert!(matches!(say(&brain(), said), Resolution::Act { .. }), "{said}"); }
}

#[test]
fn an_editor_has_its_own_terminal() {
    let b = brain();
    let on = |app: &str, said: &str| b.resolve(&Input { text: said, alternatives: &[], partial: false, asr_confidence: 1.0, recent: &Recent::default(), ctx: &DesktopContext { windows: vec![window(1, app, "x")] } });
    for said in ["open the terminal here", "open terminal", "close the terminal", "go to line 3"] { assert!(matches!(on("code", said), Resolution::Escalate { .. }), "{said}"); }
    assert!(matches!(on("chrome", "open terminal"), Resolution::Act { .. }));
}

#[test]
fn the_topic_of_an_article_is_searched() {
    let b = brain();
    let plan = |text: &str| b.plan(&Input { text, alternatives: &[], partial: false, asr_confidence: 1.0, recent: &Recent::default(), ctx: &DesktopContext::default() }).commands.into_iter().map(|c| c.actions).collect::<Vec<_>>().concat();
    let wanted = plan("open wikipedia and search for the taj mahal");
    assert!(!wanted.is_empty());
    assert_eq!(plan("open wikipedia and find the article about the taj mahal"), wanted);
    let long = plan("open wikipedia, look up the speed of light and use the calculator to find how far it goes in one minute");
    assert!(!format!("{long:?}").contains("calculator"), "{long:?}");
}

/// What went to the AI most often although it needs no judgement, each with what sounds like it and still does.
#[test]
fn frequent_requests_need_no_ai() {
    let mut b = brain();
    let mut apps = entries(APPS);
    apps.push(AppEntry { id: "ms-settings:sound".into(), name: "Sound settings".into(), aliases: vec![] });
    b.set_apps(&apps);
    let on = |app: &str, title: &str, said: &str| signature(&b.resolve(&Input { text: said, alternatives: &[], partial: false, asr_confidence: 1.0, recent: &Recent::default(), ctx: &DesktopContext { windows: vec![window(1, app, title)] } }));
    let (page, notes, folder, code) = (("chrome", "India - Wikipedia - Google Chrome"), ("notepad", "x.txt - Notepad"), ("explorer", "Docs - File Explorer"), ("code", "a.py - Visual Studio Code"));
    let (slides, show) = (("powerpnt", "Presentation1 - PowerPoint"), ("powerpnt", "PowerPoint Slide Show - Presentation1"));
    let wiki = |q: &str| format!("url:en.wikipedia.org/w/index.php?search={q}");
    for (front, want, said) in [
        // sites, and addresses called a website
        (page, "url:khanacademy.org", &["open khan academy", "khan academy khol do"][..]), (page, "url:espncricinfo.com", &["espncricinfo kholo", "take me to espncricinfo"]), (page, "url:ndtv.com", &["go to ndtv", "open ndtv website"]),
        (page, "url:w3schools.com", &["open w3schools", "w3schools khol do"]), (page, "url:archive.org", &["open archive.org website"]), (page, "url:open.spotify.com", &["open open.spotify.com website"]),
        (notes, "key:ctrl+a", &["sab select karo", "sab kuch select kar do", "select all karo", "सब सेलेक्ट करो"]),
        (notes, "key:ctrl+z", &["ctrl z", "control z", "control z dabao", "press control z"]), (notes, "key:ctrl+shift+t", &["control shift t"]),
        (notes, "type:good morning", &["write good morning", "good morning likho", "please write good morning here"]), (notes, "type:thank you", &["write thank you here", "thank you likh do"]), (notes, "type:नमस्ते", &["नमस्ते लिखो"]),
        (folder, "right:fg", &["right side pe laga do", "isko right side pe laga do", "ise right side me karo", "राइट साइड पे लगा दो"]), (folder, "left:fg", &["left side pe laga do", "window ko left me laga do"]),
        (folder, "path:", &["open C drive", "c drive kholo", "go to the C drive", "open drive c"]),
        (page, "key:ctrl+f+type:india", &["find india on this page", "search for india on this page", "search this page for india"]),
        (folder, "key:ctrl+shift+2", &["show the files as large icons", "large icons me dikhao"]), (folder, "key:ctrl+shift+6", &["back to details view", "details view"]), (folder, "key:alt+up", &["go up one folder", "ek folder upar jao"]),
        (slides, "key:f5", &["start the slideshow", "slideshow shuru karo", "slideshow chalu karo"]), (show, "key:escape", &["end the slideshow", "slideshow band karo"]), (slides, "key:ctrl+m", &["add a new slide", "ek nayi slide banao"]),
        (code, "key:ctrl+n", &["make a new file", "nayi file banao"]), (code, "key:ctrl+/", &["comment out this line", "is line ko comment karo"]),
        (notes, "vol:unmute", &["awaaz chalu karo", "sound on karo", "आवाज़ चालू करो"]),
        (page, "nothing", &["nothing", "haan theek hai"]), (page, "control:stop", &["kuch mat karo"]),
        (page, "url:google.com/maps/dir/delhi/agra", &["show me the way from delhi to agra", "show me the way from delhi to agra on google maps", "directions from delhi to agra", "delhi se agra ka rasta dikhao"]),
    ] { for said in said { assert_eq!(on(front.0, front.1, said), want, "{said}"); } }
    for said in ["wikipedia pe chandrayaan 3 ka article kholo", "open the wikipedia article about chandrayaan 3", "open chandrayaan 3 on wikipedia"] { assert_eq!(on(page.0, page.1, said), wiki("chandrayaan+3"), "{said}"); }
    // The phrases of one program do not change what is guessed elsewhere.
    assert_eq!(on(page.0, page.1, "you can start the music again"), "media:play");
    let here = std::env::current_dir().unwrap().display().to_string();
    for said in [format!("open the folder {here}"), format!("open {here}"), format!("{here} kholo")] { assert!(on(folder.0, folder.1, &said).starts_with("path:"), "{said}"); }

    for (front, said) in [
        (page, "is khan academy free"), (notes, "sab files select karo"), (notes, "control the music volume of spotify"), (notes, "press control enter"), (notes, "ctrl alt delete"),
        (notes, "write a good morning message"), (notes, "write good morning in hindi"), (notes, "buy milk likho"), (notes, "ek kavita likho"), (notes, "write thank you to rahul and send it"), (notes, "write"),
        (folder, "right side wala kholo"), (folder, "format the D drive"), (folder, "open a drive"), (folder, "delete the files on D drive"), (folder, "how much space is left on C drive"), (folder, "open the folder D:\\no such folder here"), (folder, "delete D:\\no such folder here"),
        (page, "find the cheapest phone on this page"), (page, "find errors on this page"), (page, "find me a contact address on this page"), (page, "delete india on this page"), (notes, "find india on this page"), (page, "play india on this page"),
        (page, "show the files as large icons"), (page, "go up one folder"), (notes, "start the slideshow"), (slides, "end the slideshow"), (show, "add a new slide"), (slides, "add a new slide about mars"), (slides, "delete this slide"),
        (notes, "comment out this line"), (page, "comment on this post"), (folder, "make a new file"), (code, "make a new file called a.py"),
        (page, "how do i get from india gate to red fort"), (page, "show me the way from here to agra"), (page, "show me the way from delhi to agra by train"), (page, "book a train from delhi to agra"), (page, "delhi se agra kitna door hai"),
        (page, "open the first article on wikipedia"), (page, "summarise the wikipedia article about mars"), (page, "open this on wikipedia"), (page, "what is 12 plus 7"),
    ] { assert!(!acts(&on(front.0, front.1, said)), "{said}: {}", on(front.0, front.1, said)); }
}

#[test]
fn amazon_opens_in_the_users_country() {
    let mut b = common::brain();
    let ctx = skyfall_core::DesktopContext::default();
    let url = |b: &skyfall_brain::Brain, text: &str| match b.resolve(&skyfall_brain::Input { text, alternatives: &[], partial: false, asr_confidence: 1.0, ctx: &ctx, recent: &Default::default() }) {
        skyfall_core::Resolution::Act { actions, .. } => match &actions[..] { [skyfall_core::Action::OpenUrl { url }] => url.clone(), a => format!("{a:?}") },
        r => format!("{r:?}"),
    };
    b.set_country("IN");
    assert_eq!([url(&b, "open amazon"), url(&b, "search amazon for hair dryer"), url(&b, "open amazon.com"), url(&b, "open youtube")],
        ["https://www.amazon.in", "https://www.amazon.in/s?k=hair+dryer", "https://amazon.com", "https://www.youtube.com"]);
    b.set_country("LK");
    assert_eq!(url(&b, "search amazon for hair dryer"), "https://www.amazon.com/s?k=hair+dryer");
}

#[test]
fn what_only_sounds_like_a_command_is_left_to_the_ai() {
    let b = brain();
    let wrong: Vec<_> = include_str!("meant_otherwise.tsv").lines().filter(|l| !l.starts_with('#')).filter_map(|l| {
        let (said, want) = l.split_once('\t')?;
        let got = signature(&say(&b, said));
        (if want == "-" { acts(&got) } else { got != want }).then(|| format!("{said}: want {want}, got {got}"))
    }).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn files_are_converted_without_the_ai() {
    let b = brain();
    let got = |text: &str| match say(&b, text) { Resolution::Act { actions, .. } => match &actions[..] { [Action::ConvertFile { paths, to }] => Some((*to, paths.first().map(|p| p.rsplit('\\').next().unwrap().to_owned()))), _ => None }, _ => None };
    for (text, to, newest) in [
        ("convert this pdf to word", FileKind::Docx, None), ("Please convert this PDF into a Word document.", FileKind::Docx, None), ("turn this into a pdf", FileKind::Pdf, None),
        ("convert these pictures to pdf", FileKind::Pdf, None), ("convert this picture to jpg", FileKind::Jpg, None), ("convert this pdf to text", FileKind::Txt, None),
        ("convert the pdf I downloaded today to word", FileKind::Docx, Some("*.pdf")), ("convert the latest pdf to pictures", FileKind::Png, Some("*.pdf")), ("convert the pdf I just downloaded to a word file", FileKind::Docx, Some("*.pdf")),
    ] { assert_eq!(got(text), Some((to, newest.map(str::to_owned))), "{text}"); }
    for text in ["convert 20 dollars to euros", "convert this pdf to word and send it to Sam", "convert the tax pdf to word", "convert the pdf I downloaded yesterday to word", "turn this into a poem", "don't convert this pdf to word", "turn it into a pdf", "convert this page to german",
        "how do I convert a pdf to word", "convert the latest picture to pdf", "change this to dark mode", "save this as a pdf"] { assert_eq!(got(text), None, "{text}"); }
}
