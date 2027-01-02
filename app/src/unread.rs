//! "Any new messages?": who wrote and how many, from what the apps and tabs that are open show anyway. Never opens a chat, because that marks it
//! as read, and for the same reason never brings one to the front. Names and counts are only shown, never logged or given to an AI.
use super::*;
use skyfall_core::policy::is_browser;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Place { Telegram, Discord, X, WhatsApp, Gmail }
use Place::*;
const ALL: [Place; 5] = [Telegram, Discord, X, WhatsApp, Gmail];

/// What was seen in one place. `who`: the chats that say by whom they are.
#[derive(Debug, Default, PartialEq)]
struct Seen { count: Option<u32>, who: Vec<String>, signed_out: bool, /** Its list of chats could be read. */ listed: bool }

/// The places that are asked about, all of them if none is named. None if the sentence is, or also asks for, something else.
pub(super) fn asked(text: &str) -> Option<Vec<Place>> {
    const AROUND: &str = "check if there is are a an the on in at my me have i've i got do did get for please can could you whether see look or and hey ok okay skyjet all of now just come came \
        kya koi aaya aaye aayi aya aye ayi hai hain pe par mein dekho dekh karo kar zara to ki ka ke mere mera meri \
        क्या कोई आया आए आये आई है हैं पे पर में देखो देख चेक करो कर ज़रा तो कि मेरे मेरा मेरी और";
    const NEW: &str = "any new unread naya naye nayi koi kya aaya aaye aayi aya aye ayi check नया नए नये नई कोई क्या आया आए आये आई चेक";
    const MESSAGE: &str = "message messages msg msgs dm dms मैसेज मैसेजेस संदेश";
    const MAIL: &str = "email emails mail mails ईमेल मेल";
    let (words, mut places) = (spoken_words(text), vec![]);
    let has = |list: &str, w: &str| list.split_whitespace().any(|l| spoken_words(l).first().is_some_and(|l| l == w));
    let (mut new, mut thing) = (false, false);
    for w in &words {
        let place = match w.as_str() { "telegram" | "टेलीग्राम" => Some(Telegram), "discord" | "डिस्कॉर्ड" => Some(Discord), "x" | "twitter" | "ट्विटर" => Some(X), "whatsapp" | "व्हाट्सएप" | "व्हाट्सऐप" => Some(WhatsApp), "gmail" | "जीमेल" => Some(Gmail), w if has(MAIL, w) => { thing = true; Some(Gmail) } _ => None };
        new |= has(NEW, w);
        thing |= has(MESSAGE, w);
        match place { Some(p) => if !places.contains(&p) { places.push(p) }, None if has(AROUND, w) || has(NEW, w) || has(MESSAGE, w) => {} None => return None }
    }
    // "New message on Gmail" alone is how a new one is written.
    let asks = words.iter().any(|w| w != "new" && (has(NEW, w) || ["is", "are", "have", "got", "see", "look"].contains(&w.as_str())));
    (new && thing && asks).then_some(places)
}

impl Place {
    fn name(self) -> &'static str { match self { Telegram => "Telegram", Discord => "Discord", X => "X", WhatsApp => "WhatsApp", Gmail => "Gmail" } }
    fn app(self, exe: &str) -> bool { match self { Telegram => exe == "telegram", Discord => exe.starts_with("discord"), WhatsApp => exe.starts_with("whatsapp"), X | Gmail => false } }
    /// Whether a tab with this title, or a browser window with it in front, is this place. Without the address the title has to be just so.
    fn tab(self, title: &str) -> bool {
        let t = counted(title).1;
        let is = |name: &str| t == name || t.strip_prefix(name).is_some_and(|r| r.starts_with(" - ") || r.starts_with(" — ") || r.starts_with(" and "));
        match self {
            Telegram => is("Telegram") || is("Telegram Web"), WhatsApp => is("WhatsApp") || is("WhatsApp Web") || is("WhatsApp Business"),
            Discord => is("Discord") || t.starts_with("Discord | "), X => t.ends_with(" / X") || t.contains(" / X - ") || t.contains(" / X — ") || t.contains(" / X and "),
            Gmail => t.contains('@') && (t.ends_with(" - Gmail") || t.contains(" - Gmail - ") || t.contains(" - Gmail — ") || t.contains(" - Gmail and ")),
        }
    }
    fn site(self) -> &'static str { match self { Telegram => "web.telegram.org", Discord => "discord.com", X => "x.com", WhatsApp => "web.whatsapp.com", Gmail => "mail.google.com" } }

    /// The number the title shows: "(3) WhatsApp", "Telegram (3)", "Inbox (3) - a@b.c - Gmail".
    fn in_title(self, title: &str) -> Option<u32> {
        counted(title).0.or_else(|| match self {
            Telegram => title.trim_end().strip_suffix(')')?.rsplit_once('(')?.1.parse().ok(),
            Gmail => title.split_once(" (")?.1.split_once(')')?.0.replace([',', '.'], "").parse().ok(),
            _ => None,
        })
    }

    /// shortcut: the shapes are those these apps are known to have, in English, and were not tried on the real ones; whatever does not fit gives a count without names, or nothing.
    fn read(self, title: &str, rows: &[UiElement]) -> Seen {
        let mut s = Seen { count: self.in_title(title), ..Default::default() };
        let mut found = 0;
        for e in rows.iter().filter(|e| e.role != "document" && e.role != "tabitem") {
            let n = e.name.trim();
            let low = n.to_lowercase();
            if matches!(e.role.as_str(), "button" | "hyperlink") && ["log in", "sign in", "login", "log in with qr code", "log in by phone number"].contains(&low.as_str()) || ["scan the qr code", "log in to telegram by qr code", "scan to log in", "steps to log in"].iter().any(|t| low.starts_with(t)) { s.signed_out = true; }
            match self {
                // The link to the messages is on every page: "Direct Messages (2 unread conversations)".
                X => if matches!(e.role.as_str(), "hyperlink" | "button") && ["direct messages", "messages", "chat"].iter().any(|t| low == *t || low.starts_with(&format!("{t} ("))) {
                    s.listed = true;
                    s.count = Some(low.split_once('(').and_then(|(_, r)| number(r)).unwrap_or(0));
                },
                Discord => {
                    let direct = low.ends_with("(direct message)") || low.ends_with("(group message)");
                    s.listed |= direct || low == "direct messages";
                    // "unread, Asha (direct message)", "2 mentions, Chess club". Channels that only have something new are not meant for the user.
                    let Some((mark, name)) = n.split_once(',') else { continue };
                    let mark = mark.trim().to_lowercase();
                    if direct && mark.contains("unread") || mark.ends_with("mention") || mark.ends_with("mentions") { found += 1; s.add(name.rsplit_once(" (").map_or(name, |x| if direct { x.0 } else { name })); }
                }
                Gmail => {
                    s.listed |= low.starts_with("inbox");
                    if let Some(from) = low.starts_with("unread,").then(|| n.split(',').nth(1)).flatten() { s.add(from); }
                }
                Telegram | WhatsApp => {
                    if !matches!(e.role.as_str(), "listitem" | "dataitem" | "hyperlink" | "button" | "treeitem") { continue; }
                    let Some((name, rest)) = before_time(n) else { continue };
                    s.listed = true;
                    let rest = rest.to_lowercase();
                    if rest.trim_end().ends_with("unread message") || rest.trim_end().ends_with("unread messages") { found += 1; s.add(name); }
                }
            }
        }
        if found > 0 || s.listed && s.count.is_none() && !matches!(self, Gmail | X) { s.count = Some(s.count.unwrap_or(0).max(found)); }
        s
    }
}
impl Seen {
    /// shortcut: what a page calls itself is cut short and shown as it is; it goes to the screen only.
    fn add(&mut self, name: &str) {
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
        if !name.is_empty() && !self.who.contains(&name) { self.who.push(name); }
    }
}

/// "(3) Home / X" and "• Discord": the number, and the title without it.
fn counted(title: &str) -> (Option<u32>, &str) {
    let t = title.trim_start_matches(['•', '*', ' ', '\u{200e}']);
    let Some((n, rest)) = t.strip_prefix('(').and_then(|r| r.split_once(')')) else { return (None, t) };
    n.trim_end_matches('+').parse().map_or((None, t), |n| (Some(n), rest.trim_start()))
}
fn number(s: &str) -> Option<u32> { s.trim_start().split(|c: char| !c.is_ascii_digit()).next()?.parse().ok() }

/// A row of a list of chats reads "Asha 10:24 see you there 2 unread messages": the name is what stands before the time. What follows is the message.
fn before_time(row: &str) -> Option<(&str, &str)> {
    let mut at = 0;
    for w in row.split_whitespace() {
        let start = at + row[at..].find(w)?;
        at = start + w.len();
        let word = w.trim_matches(',');
        let digits = |sep| word.split(sep).count() > 1 && word.split(sep).all(|p| !p.is_empty() && p.len() <= 4 && p.bytes().all(|b| b.is_ascii_digit()));
        if start > 0 && (digits(':') || digits('/') || digits('.') || ["yesterday", "today", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "mon", "tue", "wed", "thu", "fri", "sat", "sun"].contains(&word.to_lowercase().as_str())) { return Some((row[..start].trim_end_matches([' ', ',']), &row[at..])); }
    }
    None
}

fn one(place: Place, s: &Seen) -> String {
    let n = place.name();
    let plural = |k: u32, what: &str| format!("{k} {what}{}", if k == 1 { "" } else { "s" });
    match (s.count, s.who.as_slice()) {
        _ if s.signed_out => format!("{n}: signed out"),
        (Some(0), []) if s.listed => format!("{n}: none"),
        (None | Some(0), []) => format!("{n}: shows nothing new"),
        (c, []) => match place {
            X if !s.listed => format!("{n}: {} new, messages and notifications together", c.unwrap_or(0)),
            Gmail => format!("{n}: {} unread", c.unwrap_or(0)),
            _ => format!("{n}: {} new", c.unwrap_or(0)),
        },
        (c, who) => {
            let rest = who.len().saturating_sub(5);
            let names = match who { [a] => a.clone(), _ if rest > 0 => format!("{} and {rest} more", who[..5].join(", ")), _ => format!("{} and {}", who[..who.len() - 1].join(", "), who[who.len() - 1]) };
            // More than the list has in view.
            let all = c.filter(|c| *c as usize > who.len()).map(|c| format!(" ({c} in all)")).unwrap_or_default();
            match place { Gmail => format!("{n}: {} unread, the latest from {names}", c.unwrap_or(0).max(who.len() as u32)), _ => format!("{n}: {}, from {names}{all}", plural(who.len() as u32, "chat")) }
        }
    }
}

impl Runtime {
    /// Looks into each place, beside a running task, and shows one short list.
    pub(super) fn check_messages(self: &Arc<Self>, text: &str, places: Vec<Place>) {
        { let mut i = lock(&self.inner); (i.early, i.last_partial) = (None, None); }
        self.drop_guess();
        self.attend();
        self.say("user", text);
        let (me, permit) = (self.clone(), self.user_gate.permit());
        std::thread::spawn(move || {
            let (id, start) = (me.id(), Instant::now());
            let step = |status| me.step(Step { id, label: "Check for new messages".into(), status, detail: None, ms: Some(start.elapsed().as_secs_f64() * 1e3) });
            step(StepStatus::Running);
            let mut told = vec![];
            for p in if places.is_empty() { ALL.to_vec() } else { places.clone() } {
                if permit.check().is_err() { return step(StepStatus::Cancelled); }
                match me.look_for(p, !places.is_empty(), &permit) { Ok(s) => told.push(one(p, &s)), Err(why) if !places.is_empty() => told.push(format!("{}: {why}", p.name())), Err(_) => {} }
            }
            if permit.cancelled() { return step(StepStatus::Cancelled); }
            step(StepStatus::Done);
            // A notice is not among what a later request tells the AI.
            me.say("notice", &if told.is_empty() { "None of Telegram, Discord, X, WhatsApp and Gmail is open.".into() } else { told.join(". ") + "." });
        });
    }

    fn look_for(self: &Arc<Self>, p: Place, named: bool, permit: &Permit) -> Result<Seen, &'static str> {
        if let Some(s) = self.place(p)? { return Ok(s); }
        // Only X is opened for this: its start page shows the number and is no chat.
        if p != X || !named || !self.settings().mode.acts() || !self.at_rest() { return Err("not open"); }
        self.perform(&Action::OpenUrl { url: "https://x.com/home".into() }, Origin::User, permit, "Open X".into(), None).map_err(|_| "could not be opened")?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(8) && permit.check().is_ok() {
            if let Ok(Some(s)) = self.place(p) && (s.listed || s.signed_out) { return Ok(s); }
            std::thread::sleep(Duration::from_millis(300));
        }
        Err("opened, but it does not show its messages")
    }

    /// What the app or tab shows now, without touching it. None if there is none.
    fn place(&self, p: Place) -> Result<Option<Seen>, &'static str> {
        let all = self.desktop.context().windows;
        let (windows, private): (Vec<WindowInfo>, Vec<WindowInfo>) = all.into_iter().partition(|w| !self.hidden(&w.app));
        let read = |w: &WindowInfo, title: &str| {
            let mut s = p.read(title, &[]);
            // A minimized window draws nothing. An app that nobody has read yet takes a moment to tell its controls.
            for _ in 0..3 {
                if w.minimized || s.listed || s.signed_out { break; }
                s = p.read(title, &self.desktop.inspect(w.hwnd).unwrap_or_default());
                if !(s.listed || s.signed_out) { std::thread::sleep(Duration::from_millis(250)); }
            }
            s
        };
        if let Some(w) = windows.iter().find(|w| p.app(&w.app)) { return Ok(Some(read(w, &w.title))); }
        let tabs = self.desktop.tabs();
        let known = |hwnd| windows.iter().find(|w| w.hwnd == hwnd);
        let at_site = |a: &str| { let host = a.split_once("://").map_or(a, |x| x.1).split(['/', '?', '#']).next().unwrap_or_default(); host == p.site() || host.strip_suffix(p.site()).is_some_and(|h| h.ends_with('.')) };
        let (shown, behind): (Vec<_>, Vec<_>) = tabs.iter().filter(|t| at_site(&t.address)).partition(|t| t.active);
        if let Some((t, w)) = shown.iter().find_map(|t| Some((t, known(t.hwnd)?))) { return Ok(Some(read(w, &t.title))); }
        let browsers: Vec<_> = windows.iter().filter(|w| is_browser(&w.app)).collect();
        if let Some(w) = browsers.iter().find(|w| p.tab(&w.title) && !tabs.iter().any(|t| t.hwnd == w.hwnd && t.active)) { return Ok(Some(read(w, &w.title))); }
        // A tab in the background has only its title. Bringing it to the front could mark an open chat as read.
        if let Some(t) = behind.iter().find(|t| known(t.hwnd).is_some()) { return Ok(Some(p.read(&t.title, &[]))); }
        for w in browsers.iter().filter(|w| !w.minimized) {
            let rows = self.desktop.inspect(w.hwnd).unwrap_or_default();
            // Tabs stand before the page, which could have some of its own.
            if let Some(t) = rows.iter().take_while(|e| e.role != "document").find(|e| e.role == "tabitem" && p.tab(&e.name)) { return Ok(Some(p.read(&t.name, &[]))); }
        }
        if private.iter().any(|w| p.app(&w.app)) { return Err("on your list of private apps, so not read"); }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(all: &[(&str, &str)]) -> Vec<UiElement> { all.iter().map(|(role, name)| UiElement { role: (*role).into(), name: (*name).into(), ..Default::default() }).collect() }

    #[test]
    fn knows_when_it_is_asked_and_about_what() {
        for (t, p) in [("Check if there is a new message on X, Discord, Telegram, if any.", vec![X, Discord, Telegram]), ("any new messages?", vec![]), ("Skyjet, check my messages", vec![]), ("do I have unread mails", vec![Gmail]),
            ("Telegram pe koi naya message aaya hai kya", vec![Telegram]), ("any new messages on WhatsApp and Gmail", vec![WhatsApp, Gmail]), ("क्या कोई नया मैसेज आया है", vec![])] { assert_eq!(asked(t), Some(p), "{t}"); }
        // Something else, or more than that, is for the AI.
        for t in ["new message on Gmail", "new message", "message", "open Telegram", "check messages from Asha", "any new messages on Telegram and reply to them", "what does the new message on Discord say", "send a message on Telegram", "check my mail for the invoice", "check this", "is there a message in the bottle film"] { assert_eq!(asked(t), None, "{t}"); }
    }

    /// Written by hand after the shapes these apps are known to have. Every name is made up.
    #[test]
    fn says_who_and_how_many_and_never_what() {
        let chats = rows(&[("dataitem", "Asha Rao 10:24 see you at 11:30, bring 2 books 2 unread messages"), ("dataitem", "Chess club Yesterday Ravi: 5 unread messages in my box"), ("dataitem", "Ravi 9:10 ok")]);
        for (place, title, rows, want) in [
            (WhatsApp, "WhatsApp", chats.clone(), "WhatsApp: 1 chat, from Asha Rao"),
            (Telegram, "Telegram (4)", rows(&[("listitem", "Ravi, 09:10, where are you, 3 unread messages"), ("listitem", "Asha, Mon, hi, 1 unread message")]), "Telegram: 2 chats, from Ravi and Asha (4 in all)"),
            (Telegram, "Telegram (4)", vec![], "Telegram: 4 new"),
            (Telegram, "Telegram", vec![], "Telegram: shows nothing new"),
            (Telegram, "Telegram Web", rows(&[("button", "LOG IN BY PHONE NUMBER")]), "Telegram: signed out"),
            (WhatsApp, "WhatsApp", rows(&[("dataitem", "Ravi 9:10 ok")]), "WhatsApp: none"),
            (Discord, "(3) Discord | Friends", rows(&[("treeitem", "2 mentions, Chess club"), ("treeitem", "unread, Book club"), ("hyperlink", "unread, asha.r (direct message)"), ("hyperlink", "ravi (direct message)")]), "Discord: 2 chats, from Chess club and asha.r (3 in all)"),
            (Discord, "• Discord | Friends", rows(&[("treeitem", "unread, Book club"), ("hyperlink", "ravi (direct message)")]), "Discord: none"),
            (X, "(7) Home / X", rows(&[("hyperlink", "Notifications (6 unread notifications)"), ("hyperlink", "Direct Messages (1 unread conversation)")]), "X: 1 new"),
            (X, "(7) Home / X", rows(&[("hyperlink", "Messages")]), "X: none"),
            (X, "(7) Home / X", vec![], "X: 7 new, messages and notifications together"),
            (Gmail, "Inbox (1,204) - me@example.com - Gmail", rows(&[("dataitem", "unread, Book shop, Your order, 10:24, It is on its way")]), "Gmail: 1204 unread, the latest from Book shop"),
        ] { let seen = one(place, &place.read(title, &rows)); assert_eq!(seen, want); assert!(!seen.contains("see you") && !seen.contains("order")); }
        let many: Vec<_> = ["Asha", "Ravi", "Meera", "Kabir", "Neha", "Sam", "Lena"].iter().map(|n| (*n).to_owned()).collect();
        assert_eq!(one(WhatsApp, &Seen { count: Some(7), who: many, listed: true, ..Default::default() }), "WhatsApp: 7 chats, from Asha, Ravi, Meera, Kabir, Neha and 2 more");
    }

    #[test]
    fn a_page_about_an_app_is_not_the_app() {
        for (p, t) in [(Telegram, "(2) Telegram Web - Google Chrome"), (WhatsApp, "(3) WhatsApp"), (Discord, "• Discord | Friends - Brave"), (X, "(1) Asha on X: \"hi\" / X - Google Chrome"), (Gmail, "Inbox (5) - me@example.com - Gmail - Google Chrome"), (WhatsApp, "WhatsApp and 3 more pages - Personal - Microsoft Edge")] { assert!(p.tab(t), "{t}"); }
        for (p, t) in [(Telegram, "Telegram tips and tricks - Google Chrome"), (WhatsApp, "WhatsApp Messenger - Apps on the store"), (X, "Solve for X - YouTube"), (Gmail, "Sign in - Gmail"), (Discord, "Discord Nitro explained")] { assert!(!p.tab(t), "{t}"); }
    }
}
