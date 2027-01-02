//! What worked once is done again without the AI: the steps of a task up to the first one that needed its judgement.
use crate::runtime::{site, spoken_words};
use serde::{Deserialize, Serialize};
use skyfall_core::{Action, MouseButton, Target, UiElement, VolumeOp, WindowInfo, policy::is_browser};

/// One step, and what tells its place apart. Window handles, element ids and positions are other ones the next time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step { pub action: Action, app: String, title: String, site: String, role: String, name: String, /** On or off. */ state: Option<String> }

/// `whole`: these are all the steps, and there was nothing to say. Otherwise the AI goes on from there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Route { pub whole: bool, pub steps: Vec<Step> }

/// Words that point at what was there or said before, so the same sentence means something else the next time.
const DEPENDS: &[&str] = &["this", "that", "these", "those", "same", "again", "other", "another", "previous", "last", "next", "more", "here", "there", "selected", "current",
    "ye", "yeh", "yah", "wo", "woh", "isko", "usko", "iska", "uska", "ise", "use", "wahi", "yahi", "phir", "dusra", "doosra", "agla", "pichla", "yahan", "wahan", "ये", "यह", "वो", "वह", "इसको", "उसको", "इसे", "उसे", "वही", "यही", "फिर", "दूसरा", "अगला", "पिछला", "यहाँ", "वहाँ"];
/// How the request is looked up. `None` if it cannot be repeated.
pub fn key(request: &str) -> Option<String> {
    let words = spoken_words(request);
    let key = words.join(" ");
    // More than one line carries what was done already, or an answer to a question.
    (!words.is_empty() && !crate::runtime::corrects(request) && !request.contains('\n') && key.chars().count() <= 200 && !words.iter().any(|w| DEPENDS.contains(&w.as_str()))).then_some(key)
}

const NUMBERS: [&str; 13] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
fn parts(s: &str) -> Vec<String> { s.replace("%20", " ").split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect() }
/// Whether all of it comes from the user's own words. Anything else was found out or made up at the time.
fn said(text: &str, request: &str) -> bool { let words = parts(text); !words.is_empty() && words.iter().all(|w| word_said(w, request)) }
fn word_said(word: &str, request: &str) -> bool {
    let number = |w: &str| w.parse::<usize>().ok().and_then(|n| NUMBERS.get(n)).copied();
    parts(request).iter().any(|r| {
        let (short, long) = if r.len() < word.len() { (r.as_str(), word) } else { (word, r.as_str()) };
        r == word || number(word) == Some(r.as_str()) || number(r) == Some(word) || short.chars().count() >= 4 && long.starts_with(short)
    })
}
fn address_said(url: &str, request: &str) -> bool {
    const PLUMBING: &[&str] = &["search", "results", "query", "q", "s", "k", "wiki", "www", "en", "of", "the", "in", "a", "to", "for", "and"];
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    // A site the user did not name was chosen for what was in front then.
    host.rsplit_once('.').is_some_and(|(h, _)| parts(h).iter().any(|w| !["www", "en", "co", "com"].contains(&w.as_str()) && word_said(w, request)))
        && parts(path).iter().all(|w| PLUMBING.contains(&w.as_str()) || word_said(w, request))
}
/// The part of a window title that names the app or the place.
fn place(title: &str) -> &str { title.rsplit(" - ").next().unwrap_or(title) }

/// This step in a form that can be done again, or `None` if it was a matter of judgement. `begun`: an earlier step went to a place of its own, so it does not matter what was in front.
pub fn keep(a: &Action, t: &Target, els: &[UiElement], address: Option<&str>, request: &str, begun: bool) -> Option<Step> {
    let mut s = Step { action: a.clone(), app: String::new(), title: String::new(), site: String::new(), role: String::new(), name: String::new(), state: None };
    if let Some(w) = &t.window { s.app = w.app.clone(); }
    if let Some(e) = &t.element { (s.role, s.name) = (e.role.clone(), e.name.clone()); }
    let front = t.window.as_ref().is_some_and(|w| w.foreground);
    let ok = match a {
        Action::LaunchApp { name, .. } => parts(name).iter().any(|w| word_said(w, request)),
        Action::Volume { op: VolumeOp::Set(_) } | Action::Brightness { op: VolumeOp::Set(_) } => true,
        Action::OpenUrl { url } => address_said(url, request),
        // Not a file: another day another folder is open, with a file of the same name.
        Action::FocusWindow { .. } | Action::Window { hwnd: Some(_), .. } => { s.title = t.window.as_ref()?.title.clone(); said(place(&s.title), request) }
        Action::Window { hwnd: None, .. } | Action::Hotkey { .. } => begun,
        Action::TypeText { text } => begun && t.element.as_ref().is_some_and(|e| !e.is_password) && said(text, request),
        // A press by position is kept as a press on what was there. Where nothing with a name was, the route ends.
        Action::InvokeElement { .. } | Action::SetElementText { .. } | Action::Click { button: MouseButton::Left, count: 1, .. } => {
            let e = t.element.as_ref()?;
            if e.role == "checkbox" { s.state = e.value.clone(); }
            s.site = address.map(site).unwrap_or_default();
            // A link or a message in a list is what was found that day. The buttons around it stay.
            let control = ["button", "menuitem", "tab", "checkbox", "radio", "combobox", "edit"].contains(&e.role.as_str()) && e.name.chars().count() <= 40;
            let text = if let Action::SetElementText { text, .. } = a { said(text, request) } else { true };
            front && !e.is_password && !e.name.trim().is_empty() && text && (begun && control || said(&e.name, request)) && els.iter().filter(|x| s.is(x)).count() == 1
        }
        _ => false,
    };
    ok.then_some(s)
}

impl Step {
    pub fn begins(&self) -> bool { matches!(self.action, Action::LaunchApp { .. } | Action::OpenUrl { .. } | Action::FocusWindow { .. }) }
    /// Whether it has to be looked for in the window in front.
    pub fn on_control(&self) -> bool { matches!(self.action, Action::InvokeElement { .. } | Action::SetElementText { .. } | Action::Click { .. }) }
    fn is(&self, e: &UiElement) -> bool { e.enabled && e.role == self.role && e.name == self.name && (e.role != "checkbox" || e.value == self.state) }
    /// The same window as then.
    pub fn window<'a>(&self, windows: &'a [WindowInfo]) -> Option<&'a WindowInfo> { windows.iter().find(|w| w.app == self.app && w.title == self.title) }
    /// The same control as then. Two alike are none, and so is one on another site.
    pub fn control<'a>(&self, w: &WindowInfo, els: &'a [UiElement], address: Option<&str>) -> Option<&'a UiElement> {
        if w.app != self.app || is_browser(&w.app) && address.map(site).unwrap_or_default() != self.site { return None; }
        let mut found = els.iter().filter(|e| self.is(e));
        found.next().filter(|_| found.next().is_none())
    }
    /// The keyboard is where it was then.
    pub fn ready(&self, t: &Target) -> bool {
        t.window.as_ref().is_some_and(|w| w.app == self.app) && t.element.as_ref().map_or(("", ""), |e| (&e.role, &e.name)) == (&self.role, &self.name)
    }
}

impl Route {
    /// The same task for something else: what worked for "search amazon for shoes" (`old`) with what `new` has in the place of "shoes".
    /// Only for words that went into a search, an address or a field. `None` where they also chose an app, a site or something to press.
    pub fn like(&self, old: &str, new: &str) -> Option<Route> {
        // Words that begin another job, or turn the request around.
        const MORE: &[&str] = &["and", "then", "or", "but", "not", "dont", "without", "except", "aur", "phir", "nahi", "save", "send", "compare", "cheapest", "best", "sabse", "sasta", "saste", "pehla", "pehle", "first", "don't", "never", "nahin", "और", "फिर", "मत", "नहीं", "सबसे", "सस्ता", "पहला"];
        // Part of an address, so replacing it would break the address.
        const ADDRESS: &[&str] = &["search", "results", "query", "wiki"];
        let (a, b): (Vec<&str>, Vec<&str>) = (old.split(' ').collect(), new.split(' ').collect());
        let (was, now) = sought(&a, &b).or_else(|| between(&a, &b))?;
        if was.is_empty() || now.is_empty() || now.len() > 6 || now.iter().any(|w| MORE.contains(w)) || was.iter().any(|w| ADDRESS.contains(w)) { return None; }
        let mut found = false;
        let mut whole = self.whole;
        let mut steps = vec![];
        for s in &self.steps {
            // What is pressed after the search was right for the old thing: another chat, another product. From here the AI looks.
            if found && matches!(s.action, Action::InvokeElement { .. } | Action::Click { .. }) { whole = false; break; }
            let mut s = s.clone();
            // An element, a window or an app that goes by these words is another one now.
            if was.iter().any(|w| parts(&s.name).iter().chain(&parts(&s.title)).any(|p| p == w)) { return None; }
            match &mut s.action {
                Action::OpenUrl { url } => {
                    let at = url.find("://").and_then(|n| url[n + 3..].find('/').map(|m| n + 3 + m)).unwrap_or(url.len());
                    let (host, rest) = url.split_at(at);
                    if was.iter().any(|w| parts(host).iter().any(|p| p == w)) { return None; }
                    if let Some(to) = joints(rest, was).iter().find_map(|j| swap(rest, was, now, j, true)) {
                        // A search always has an answer. A page of that name may not exist, so the AI has a look at it.
                        whole &= rest.find('?').is_some_and(|q| rest[..q] == to[..q.min(to.len())]);
                        (*url, found) = (format!("{host}{to}"), true);
                    } else if parts(rest).iter().any(|p| was.contains(&p.as_str())) { return None; }
                }
                Action::TypeText { text } | Action::SetElementText { text, .. } => {
                    if let Some(to) = swap(text, was, now, " ", false) { (*text, found) = (to, true); }
                    else if parts(text).iter().any(|p| was.contains(&p.as_str())) { return None; }
                }
                a => if was.iter().any(|w| parts(&format!("{a:?}")).iter().any(|p| p == w)) { return None; },
            }
            steps.push(s);
        }
        found.then_some(Route { whole, steps })
    }
}
/// What differs between two requests that begin and end alike.
fn between<'a>(a: &'a [&'a str], b: &'a [&'a str]) -> Option<(&'a [&'a str], &'a [&'a str])> {
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    (start + end >= 2).then(|| (&a[start..a.len() - end], &b[start..b.len() - end]))
}
/// What each of two requests looks for in the same place, however it is put: "find lamps on amazon" and "amazon pe chappal dikhao".
fn sought<'a>(a: &'a [&'a str], b: &'a [&'a str]) -> Option<(&'a [&'a str], &'a [&'a str])> {
    const FIND: &[&str] = &["search", "find", "show", "look", "dikhao", "dikha", "dhundo", "dhundho", "dhoondo", "khojo", "सर्च", "दिखाओ", "ढूंढो", "ढूँढो", "खोजो"];
    const AROUND: &[&str] = &["me", "a", "an", "the", "some", "for", "up", "please", "can", "could", "you", "karo", "kar", "do", "करो", "कर", "दो"];
    const BEFORE: &[&str] = &["on", "in", "at", "from"];
    const AFTER: &[&str] = &["pe", "par", "mein", "me", "se", "पे", "पर", "में", "से"];
    // Pages of the user's own there, not something to search for.
    const OWN: &[&str] = &["my", "mera", "meri", "mere", "cart", "order", "orders", "wishlist", "history", "account", "profile", "settings", "inbox", "messages", "notifications", "subscriptions", "trending", "home", "मेरा", "मेरी", "मेरे"];
    fn one<'a>(s: &'a [&'a str], other: &[&str]) -> Option<&'a [&'a str]> {
        let finds = |w: &str| FIND.contains(&w);
        // Words of both requests name the place.
        let place = |w: &str| other.contains(&w) && !finds(w) && ![AROUND, BEFORE, AFTER].iter().any(|l| l.contains(&w));
        let thing = |i: usize| !(finds(s[i]) || place(s[i]) || AROUND.contains(&s[i])
            || BEFORE.contains(&s[i]) && s.get(i + 1).is_some_and(|w| place(w)) || AFTER.contains(&s[i]) && i > 0 && place(s[i - 1]));
        let found = &s[(0..s.len()).find(|i| thing(*i))?..=(0..s.len()).rfind(|i| thing(*i))?];
        // Without a word for searching it is another job, such as "play". Anything on both sides of the place is more than the thing.
        (s.iter().any(|w| finds(w)) && s.iter().any(|w| place(w)) && !found.iter().any(|w| finds(w) || place(w) || OWN.contains(w))).then_some(found)
    }
    Some((one(a, b)?, one(b, a)?))
}
/// What stands between words there. One word alone does not show it, and a path is written differently from a query.
fn joints(rest: &str, was: &[&str]) -> &'static [&'static str] {
    let path = rest.split('?').next().unwrap_or(rest);
    if was.len() > 1 || !parts(path).iter().any(|p| p == was[0]) { &["+", "%20", "_", "-"] } else if path.contains("/wiki/") { &["_"] } else { &["-"] }
}
/// `was`, joined by `j`, replaced by `now` in the same writing. Only whole words.
fn swap(text: &str, was: &[&str], now: &[&str], j: &str, web: bool) -> Option<String> {
    let (low, want) = (text.to_ascii_lowercase(), was.join(j));
    let at = low.find(&want)?;
    let after = at + want.len();
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    // "%20shoes" ends with a digit that is no part of the word.
    if !(edge(low[..at].chars().last()) || low[..at].ends_with("%20")) || !edge(low[after..].chars().next()) || low[after..].contains(&want) { return None; }
    let big = text[at..].starts_with(|c: char| c.is_ascii_uppercase());
    let words: Vec<String> = now.iter().map(|w| {
        let w: String = if big { w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect() } else { (*w).into() };
        if web { w.bytes().map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") }).collect() } else { w }
    }).collect();
    Some(format!("{}{}{}", &text[..at], words.join(j), &text[after..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_that_points_at_something_is_never_repeated() {
        assert_eq!(key("Open YouTube, and search lofi!").as_deref(), Some("open youtube and search lofi"));
        for s in ["zip this folder", "do the same for tigers", "open the next one", "open it\n<done>x</done>", "ye wala kholo", "?"] { assert_eq!(key(s), None, "{s}"); }
    }

    #[test]
    fn only_what_the_user_said_is_repeated() {
        for (url, request, want) in [
            ("https://www.youtube.com/results?search_query=10+minute+yoga", "open youtube and find a ten minute yoga video", true),
            ("https://en.wikipedia.org/wiki/Lion", "open three wikipedia tabs about lions and tigers", true),
            ("https://en.wikipedia.org/wiki/Speed_of_light", "look up the speed of light on wikipedia", true),
            ("https://www.youtube.com/results?search_query=shoes", "search for shoes and open the first one", false),
            ("https://www.amazon.in/s?k=shoes", "search for shoes in red", false),
            ("https://www.amazon.in/s?k=logitech+m185", "find the logitech m185 on amazon", true),
            ("https://www.amazon.in/dp/B0HP28XSZ9", "open the cheapest keyboard on amazon", false),
            ("https://www.youtube.com/watch?v=dQw4w9WgXcQ", "play a yoga video on youtube", false),
            ("https://some-blog.example/ai-beats-go", "open the top story on hacker news", false),
        ] { assert_eq!(address_said(url, request), want, "{url}"); }
        assert!(!said("299792458*60=", "how far does light go in a minute"));
        assert!(!said("", "anything"));
        let t = Target::default();
        assert!(keep(&Action::OpenPath { path: r"C:\a\notes.txt".into() }, &t, &[], None, "open the notes file", false).is_none());
        assert!(keep(&Action::OpenUrl { url: "https://en.wikipedia.org/wiki/Lion".into() }, &t, &[], None, "open the lion page on wikipedia", false).is_some());
    }

    #[test]
    fn what_worked_for_one_thing_works_for_another() {
        let step = |action| Step { action, app: String::new(), title: String::new(), site: String::new(), role: String::new(), name: String::new(), state: None };
        let open = |url: &str| Route { whole: true, steps: vec![step(Action::OpenUrl { url: url.into() })] };
        let like = |url: &str, old: &str, new: &str| open(url).like(old, new).map(|r| (if let Action::OpenUrl { url } = &r.steps[0].action { url.clone() } else { String::new() }, r.whole));
        let shop = "https://www.amazon.in/s?k=yoga+mat";
        assert_eq!(like(shop, "search amazon for yoga mat", "search amazon for desk lamp & bulb"), Some(("https://www.amazon.in/s?k=desk+lamp+%26+bulb".into(), true)));
        assert_eq!(like("https://en.wikipedia.org/wiki/Eiffel_Tower", "open the wikipedia page of the eiffel tower", "open the wikipedia page of the taj mahal"), Some(("https://en.wikipedia.org/wiki/Taj_Mahal".into(), false)));
        for (old, new) in [("search amazon for yoga mat", "search amazon for lamps and buy one"), ("search amazon for yoga mat", "search flipkart for yoga mat"), ("search amazon for yoga mat", "do not search amazon for yoga mat"),
            ("search amazon for yoga mat", "search amazon for the cheapest lamp"), ("yoga mat", "desk lamp"), ("search amazon for yoga mat", "search amazon for yoga mat")] { assert_eq!(like(shop, old, new), None, "{new}"); }
        assert_eq!(like("https://www.youtube.com/", "open youtube in chrome", "open spotify in chrome"), None);
        let volume = Route { whole: true, steps: vec![step(Action::Volume { op: VolumeOp::Set(20) })] };
        assert!(volume.like("put the volume to 20", "put the volume to 30").is_none());
        let mut pressed = open(shop);
        pressed.steps.push(Step { name: "Yoga mat, blue".into(), role: "link".into(), ..step(Action::InvokeElement { hwnd: 1, element: 1 }) });
        assert!(pressed.like("search amazon for yoga mat", "search amazon for lamps").is_some_and(|r| !r.whole && r.steps.len() == 1), "that one is not there, so the AI looks");
        assert_eq!(like("https://en.wikipedia.org/wiki/Everest", "open the wikipedia page of everest", "open the wikipedia page of taj mahal").unwrap().0, "https://en.wikipedia.org/wiki/Taj_Mahal");
        assert_eq!(like("https://www.youtube.com/results?search_query=lofi", "youtube pe lofi search karna hai", "youtube pe lofi play karna hai"), None);
        assert_eq!(like(shop, "amazon pe yoga mat dhundo", "amazon pe lamp nahin dhundo"), None);
        // In other words, in another order and in another language.
        for (old, new, what) in [("search amazon for yoga mat", "find me a desk lamp on amazon", "desk+lamp"), ("find yoga mat on amazon", "amazon pe desk lamp dikhao", "desk+lamp"), ("amazon pe yoga mat dhundo", "can you show me the lord of the rings on amazon", "lord+of+the+rings"),
            ("find a yoga mat on amazon", "find me a desk lamp on amazon", "desk+lamp"), ("search amazon for yoga mat", "search for in the end on amazon", "in+the+end")] { assert_eq!(like(shop, old, new), Some((format!("https://www.amazon.in/s?k={what}"), true)), "{new}"); }
        for new in ["play desk lamp on amazon", "amazon pe desk lamp kharido", "find a desk lamp on flipkart", "find a desk lamp", "find a desk lamp on amazon under 500", "find the cheapest desk lamp on amazon", "find a desk lamp on amazon and buy it", "show me my orders on amazon and search lamps", "show my orders on amazon", "amazon pe cart dikhao", "open amazon"] {
            assert_eq!(like(shop, "search amazon for yoga mat", new), None, "{new}");
        }
    }

    #[test]
    fn what_was_found_is_left_to_the_ai_and_buttons_are_not() {
        let w = WindowInfo { hwnd: 7, app: "chrome".into(), title: "Mail".into(), foreground: true, ..Default::default() };
        let el = |id, role: &str, name: &str| UiElement { id, role: role.into(), name: name.into(), enabled: true, ..Default::default() };
        let press = |e: &UiElement, els: &[UiElement], begun| keep(&Action::InvokeElement { hwnd: 7, element: e.id }, &Target { window: Some(w.clone()), element: Some(e.clone()), drop: None }, els, Some("https://mail.example/inbox"), "open mail and go to drafts", begun);
        let els = [el(1, "link", "Rahul, lunch tomorrow?"), el(2, "button", "Refresh"), el(3, "link", "Drafts"), el(4, "button", "More"), el(5, "button", "More")];
        assert_eq!(press(&els[0], &els, true), None, "a message of that day");
        assert_eq!(press(&els[1], &els, false), None, "whatever was in front then");
        assert_eq!(press(&els[3], &els, true), None, "two of the same name");
        assert!(press(&els[1], &els, true).is_some());
        let s = press(&els[2], &els, false).expect("asked for by name");
        // The ids are other ones now, and the site must be the same.
        let now = [el(1, "button", "Drafts"), el(9, "link", "Drafts")];
        assert_eq!(s.control(&w, &now, Some("https://mail.example/")).map(|e| e.id), Some(9));
        assert!(s.control(&w, &now, Some("https://evil.example/")).is_none());
        assert!(s.control(&w, &now[..1], Some("https://mail.example/")).is_none());
    }

    #[test]
    fn a_switch_that_is_already_there_is_not_pressed_again() {
        let w = WindowInfo { hwnd: 7, app: "app".into(), foreground: true, ..Default::default() };
        let switch = |state: &str| UiElement { id: 1, role: "checkbox".into(), name: "Dark mode".into(), value: Some(state.into()), enabled: true, ..Default::default() };
        let s = keep(&Action::InvokeElement { hwnd: 7, element: 1 }, &Target { window: Some(w.clone()), element: Some(switch("off")), drop: None }, &[switch("off")], None, "turn on dark mode", false).unwrap();
        assert!(s.control(&w, &[switch("off")], None).is_some());
        assert!(s.control(&w, &[switch("on")], None).is_none());
    }
}
