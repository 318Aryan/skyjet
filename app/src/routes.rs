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
    (!words.is_empty() && !request.contains('\n') && key.chars().count() <= 200 && !words.iter().any(|w| DEPENDS.contains(&w.as_str()))).then_some(key)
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
        Action::OpenPath { path } => std::path::Path::new(path).file_stem().is_some_and(|n| said(&n.to_string_lossy(), request)),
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
    pub fn begins(&self) -> bool { matches!(self.action, Action::LaunchApp { .. } | Action::OpenUrl { .. } | Action::OpenPath { .. } | Action::FocusWindow { .. }) }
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
