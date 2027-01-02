//! Words in, one decision out. The order of the stages in `whole` and `clause` is the priority order.
use crate::memory::{MemorySnapshot, is_web_url};
use crate::tables::{self as t, Do};
use crate::text::{Key, Tok, decapitalize, devanagari, fold, join, join_raw, norm, number, tokenize};
use skyfall_core::{Action, AppEntry, Control, DesktopContext, FileKind, MediaOp, Resolution, VolumeOp, WindowInfo, WindowOp};
use std::collections::{HashMap, HashSet};
use std::{sync::LazyLock, time::{Duration, Instant}};

mod plan;
pub use plan::{Command, Plan};

/// Below `ACT` we ask, below `ASK` we hand over. Closing can lose work, so it needs near certainty.
const ACT: f32 = 0.72;
const ASK: f32 = 0.64;
const ACT_CLOSE: f32 = 0.9;
/// Two candidates closer than this are ambiguous.
const MARGIN: f32 = 0.06;
const TIER2: f32 = 0.74;
const TIER2_MARGIN: f32 = 0.08;
/// Weight of the first words of an app name.
const PREFIX: f32 = 0.9;
const NOTCHES: i32 = 5;
const FRESH: Duration = Duration::from_secs(30);

pub struct Input<'a> {
    pub text: &'a str,
    pub alternatives: &'a [String],
    pub partial: bool,
    pub asr_confidence: f32,
    pub ctx: &'a DesktopContext,
    pub recent: &'a Recent,
}

#[derive(Clone, Debug)]
pub struct RecentItem { pub label: String, pub actions: Vec<Action> }

/// The last few things that ran, oldest first.
#[derive(Clone, Debug, Default)]
pub struct Recent(Vec<RecentItem>, Option<Instant>);

impl Recent {
    pub fn push(&mut self, label: String, actions: Vec<Action>) {
        if self.0.len() == 8 { self.0.remove(0); }
        self.0.push(RecentItem { label, actions });
        self.1 = Some(Instant::now());
    }

    /// What "that" in "undo that" points at. Later the user has probably worked by hand since.
    fn fresh(&self) -> Option<&[Action]> { self.0.last().filter(|_| self.1.is_some_and(|t| t.elapsed() < FRESH)).map(|l| l.actions.as_slice()) }
}

#[derive(Clone, Debug, PartialEq)]
enum Goal { App(usize), Url(String), Folder(&'static str), Say(String) }

struct Name { key: Key, display: String, goal: Goal, /** 1.0 for the full name, less for a shortened one. */ weight: f32 }

pub struct Brain {
    apps: Vec<AppEntry>,
    app_names: Vec<Name>,
    names: Vec<Name>,
    vocabulary: Vec<(Key, String)>,
    corrections: Vec<(String, String)>,
    workflows: Vec<(Key, String)>,
    /// The end of Amazon's address in the user's country.
    amazon: &'static str,
}

/// A decision, and whether more words could still turn it into something else.
struct Found { res: Resolution, closed: bool }

fn found(res: Resolution, closed: bool) -> Option<Found> { Some(Found { res, closed }) }
fn act(actions: Vec<Action>, confidence: f32, label: impl Into<String>, closed: bool) -> Option<Found> {
    found(Resolution::Act { actions, confidence, label: label.into(), early: false }, closed)
}
fn ask(question: impl Into<String>, options: Vec<String>) -> Option<Found> {
    found(Resolution::Clarify { question: question.into(), options }, false)
}
fn has(list: &[&str], w: &str) -> bool { list.contains(&w) }
fn words(toks: &[Tok]) -> Vec<&str> { toks.iter().map(|t| t.norm.as_str()).collect() }
fn starts(toks: &[Tok], phrase: &str) -> Option<usize> {
    let mut n = 0;
    for p in phrase.split(' ') { if toks.get(n)?.norm != p { return None; } n += 1; }
    Some(n)
}
fn ends(toks: &[Tok], phrase: &str) -> Option<usize> {
    let at = toks.len().checked_sub(phrase.split(' ').count())?;
    starts(&toks[at..], phrase).map(|_| at)
}
/// The first phrase of `list` that starts `toks`, with the rest.
fn after<'a>(toks: &'a [Tok], list: &[&str]) -> Option<&'a [Tok]> { list.iter().find_map(|p| starts(toks, p)).map(|n| &toks[n..]) }

/// Takes a phrase of either list off the ends of a search. The flag tells whether there was one.
fn without<'a>(q: &'a [Tok], first: &[&str], last: &[&str]) -> (&'a [Tok], bool) {
    // "how to open links in a new tab"
    if q.first().is_some_and(|w| has(t::ASKING, &w.norm)) { return (q, false); }
    let start = after(q, first).unwrap_or(q);
    // "wish you were here"
    let part_of_text = |at: usize| start[at].norm == "here" && at > 0 && has(&["were", "was", "is", "are", "am", "im", "be", "been", "got", "get", "come", "comes", "of", "near", "around", "from", "to"], &start[at - 1].norm);
    let end = last.iter().find_map(|p| ends(start, p)).filter(|at| !part_of_text(*at)).unwrap_or(start.len());
    (&start[..end], start.len() < q.len() || end < start.len())
}

/// Also where nothing is known about the window.
fn browser_in_front(ctx: &DesktopContext) -> bool {
    ctx.foreground().is_some_and(|w| w.app.is_empty() && w.title.is_empty() || norm(&w.app).split(' ').any(|w| has(plan::BROWSERS, w)))
}

/// A site with a search of its own, by one of its names.
fn searchable(name: &str) -> Option<(&'static str, &'static str)> {
    t::SITES.iter().filter(|s| !s.2.is_empty()).find(|s| s.0.split('|').any(|n| norm(n) == name)).map(|s| (s.0.split('|').next().unwrap_or(s.0), s.2))
}

/// Marks a search for `page_search`.
const IN_FIELD: &str = "Search the page in front";

fn known_site(name: &str) -> bool { t::SITES.iter().any(|s| s.0.split('|').any(|n| norm(n) == name)) }

/// Whether a spoken name ("canva", "my gmail", "chess dot com") is that of the site at this address.
pub fn is_site(name: &str, address: &str) -> bool {
    let host = |a: &str| { let a = a.trim().to_lowercase(); let a = a.split_once("://").map_or(a.as_str(), |(_, r)| r).split(['/', '?', '#', ':']).next().unwrap_or_default().to_owned(); a.strip_prefix("www.").map_or(a.clone(), str::to_owned) };
    let (host, name) = (host(address), norm(name));
    let name = name.trim_start_matches("the ").trim_start_matches("my ");
    let letters: String = name.replace(" dot ", " ").split(' ').collect();
    let labels: Vec<&str> = host.split('.').collect();
    !letters.is_empty() && labels.len() > 1 && (labels[..labels.len() - 1].contains(&letters.as_str()) || labels.concat() == letters || t::SITES.iter().any(|s| s.0.split('|').any(|n| norm(n) == name) && {
        let site = s.1.trim_start_matches("https://").trim_start_matches("www.").split('/').next().unwrap_or_default();
        site == host || host.ends_with(&format!(".{site}"))
    }))
}

/// A page that may have a search field of its own, which only the AI can find. Not an empty tab and not the web search itself.
fn page_in_front(ctx: &DesktopContext) -> bool {
    let empty = |t: &str| t.is_empty() || ["new tab", "untitled", "about blank", "start page"].iter().any(|e| t.starts_with(e)) || t == "google" || t.split(' ').all(|w| has(plan::BROWSERS, w) || w == "google" || w == "mozilla");
    browser_in_front(ctx) && ctx.foreground().is_some_and(|w| !empty(&norm(w.title.split(" - ").next().unwrap_or_default())))
}

/// The searchable site that the browser in front shows, judged by the name at the end of its title: "cats - YouTube - Google Chrome".
fn site_in_front(ctx: &DesktopContext) -> Option<(&'static str, &'static str)> {
    let browser = |s: &str| s.split(' ').any(|w| has(plan::BROWSERS, w));
    let w = ctx.foreground().filter(|w| browser(&norm(&w.app)))?;
    let title = [" \u{2014} ", " \u{2013} ", " | ", " \u{b7} "].iter().fold(w.title.clone(), |t, s| t.replace(s, " - "));
    let mut parts: Vec<String> = title.split(" - ").map(norm).collect();
    // Edge puts the profile before its own name.
    while parts.last().is_some_and(|p| browser(p) || has(&["personal", "work", "inprivate"], p)) { parts.pop(); }
    if w.app == "msedge" && parts.len() > 1 && !parts.last().is_some_and(|p| known_site(p)) && known_site(&parts[parts.len() - 2]) { parts.pop(); }
    let last = parts.pop()?;
    // "YouTube and 3 more pages", "(3) YouTube"
    let last = last.split_once(" and ").filter(|(_, r)| r.contains("more page")).map_or(last.as_str(), |(site, _)| site).trim_start_matches(|c: char| c.is_ascii_digit() || c == ' ');
    if last == "google search" { return Some(("the web", t::WEB_SEARCH)); }
    searchable(last)
}

/// Phrase form used by the table: small words that never change the meaning are dropped.
fn canon(ws: &[&str]) -> String {
    ws.iter().filter(|w| !matches!(**w, "the" | "a" | "an" | "my" | "please" | "just" | "quick")).copied().collect::<Vec<_>>().join(" ")
}

struct Phrases {
    all: Vec<(String, Do)>,
    n: f32,
    exact: HashMap<String, Do>,
    idf: HashMap<String, f32>,
    index: HashMap<String, Vec<(usize, f32)>>,
    words: HashSet<String>,
    long_words: Vec<Key>,
}

/// Whole words plus the letter triples inside them, so that typos still overlap.
fn features(phrase: &str) -> Vec<(String, f32)> {
    let ws: Vec<&str> = phrase.split(' ').collect();
    let mut f: Vec<(String, f32)> = ws.iter().map(|w| ((*w).to_owned(), 1.0)).collect();
    f.extend(ws.windows(2).map(|p| (p.join(" "), 0.6)));
    for w in ws {
        let c: Vec<char> = format!("^{w}$").chars().collect();
        f.extend(c.windows(3).map(|g| (format!("#{}", g.iter().collect::<String>()), 0.35)));
    }
    f
}

static PHRASES: LazyLock<Phrases> = LazyLock::new(|| {
    let all: Vec<(String, Do)> = t::PHRASES.iter()
        .flat_map(|(ps, d)| ps.split('|').map(|p| (canon(&norm(p).split(' ').collect::<Vec<_>>()), *d))).collect();
    // What counts in one program only must be said just so, and does not weigh on the guesses about the rest.
    let guessed = |d: &Do| !matches!(d, Do::In(..) | Do::Slides(..));
    let mut df: HashMap<String, f32> = HashMap::new();
    for (p, _) in all.iter().filter(|p| guessed(&p.1)) { for f in features(p).into_iter().map(|f| f.0).collect::<HashSet<_>>() { *df.entry(f).or_default() += 1.0; } }
    let n = all.iter().filter(|p| guessed(&p.1)).count() as f32;
    let idf: HashMap<String, f32> = df.into_iter().map(|(f, d)| (f, (n / d).ln() + 1.0)).collect();
    let mut index: HashMap<String, Vec<(usize, f32)>> = HashMap::new();
    for (i, (p, _)) in all.iter().enumerate().filter(|(_, p)| guessed(&p.1)) {
        for (f, w) in vector(p, &idf, n) { index.entry(f).or_default().push((i, w)); }
    }
    let words: HashSet<String> = all.iter().filter(|p| guessed(&p.1)).flat_map(|(p, _)| p.split(' ').map(String::from)).collect();
    Phrases {
        long_words: words.iter().filter(|w| w.len() > 3).map(|w| Key::new(w)).collect(),
        exact: all.iter().cloned().collect(),
        words,
        all, idf, index, n,
    }
});

fn vector(phrase: &str, idf: &HashMap<String, f32>, n: f32) -> HashMap<String, f32> {
    let mut v: HashMap<String, f32> = HashMap::new();
    for (f, w) in features(phrase) { let i = idf.get(&f).copied().unwrap_or(n.ln() + 1.0); *v.entry(f).or_default() += w * i; }
    let len = v.values().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
    v.values_mut().for_each(|x| *x /= len);
    v
}

impl Phrases {
    /// Tier 2: the nearest example, if it is close and clearly closer than any example with another meaning.
    fn nearest(&self, phrase: &str) -> Option<(Do, f32)> {
        // An unfamiliar content word ("mute my mic") means the examples do not cover this request.
        let familiar = |w: &str| self.words.contains(w) || w.len() > 3 && { let k = Key::new(w); self.long_words.iter().any(|l| k.similarity(l) >= ACT) };
        if !phrase.split(' ').all(familiar) { return None; }
        // One word, or a piece of a sentence ("skip to", "in a new tab"), is not enough to guess from.
        if !phrase.contains(' ') || has(&["to", "in", "of"], phrase.split(' ').next()?) || has(&["to", "in", "of", "for", "with", "by"], phrase.rsplit(' ').next()?) { return None; }
        let mut score = vec![0f32; self.all.len()];
        for (f, w) in vector(phrase, &self.idf, self.n) {
            for (i, x) in self.index.get(&f).into_iter().flatten() { score[*i] += w * x; }
        }
        let best = (0..score.len()).max_by(|a, b| score[*a].total_cmp(&score[*b]))?;
        let what = self.all[best].1;
        let rival = self.all.iter().zip(&score).filter(|((_, d), _)| *d != what).map(|(_, s)| *s).fold(0.0, f32::max);
        // "save this video" is not "save this file": what it is about has to be in some example of that command.
        const ABOUT: &[&str] = &["video", "movie", "song", "track", "page", "line", "tab", "text", "file", "window", "undo", "skip", "stop", "refresh", "copy", "forward"];
        let about = |w: &str| self.all.iter().any(|(p, d)| *d == what && p.split(' ').any(|x| x == w));
        if phrase.split(' ').any(|w| has(ABOUT, w) && !about(w)) { return None; }
        (score[best] >= TIER2 && score[best] - rival >= TIER2_MARGIN).then_some((what, score[best]))
    }

    /// Whether some longer phrase starting the same way means something else.
    fn closed(&self, phrase: &str, what: Do) -> bool {
        matches!(what, Do::Ctl(Control::Stop) | Do::Undo | Do::Vol(_))
            || !self.all.iter().any(|(p, d)| *d != what && p.strip_prefix(phrase).is_some_and(|r| r.starts_with(' ')))
    }
}

fn encode(q: &str) -> String {
    q.bytes().map(|b| match b {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
        b' ' => "+".into(),
        _ => format!("%{b:02X}"),
    }).collect()
}

/// Edits the token list so that "g male" style variants, corrections and vocabulary read as intended.
fn replace_all(toks: &mut Vec<Tok>, from: &str, to: &str) {
    let mut i = 0;
    while i < toks.len() {
        if let Some(n) = starts(&toks[i..], from) {
            let src = toks[i].src;
            let new: Vec<Tok> = to.split_whitespace().map(|w| Tok { src, ..Tok::new(w) }).collect();
            let len = new.len();
            toks.splice(i..i + n, new);
            i += len;
        } else { i += 1; }
    }
}

/// "open open", "go to the go to the", "o open", "open cal open calculator", "open cal calculator"
fn drop_repeats(toks: &mut Vec<Tok>) {
    let mut i = 0;
    while i + 1 < toks.len() {
        let (a, b) = (&toks[i].norm, &toks[i + 1].norm);
        // "search for bora bora"
        let name = i > 1 && has(&["search", "google", "play", "find", "watch", "look"], &toks[0].norm);
        let same = !name && a == b && a.parse::<u32>().is_err() && a != "plus";
        // Only before a verb, so that "usb c cable" survives.
        let stutter = a.len() <= 2 && b.len() > a.len() && b.starts_with(a.as_str()) && has(t::VERBS, b);
        if same || stutter { toks.remove(i); continue; }
        let same_run = |n: usize| i + 2 * n <= toks.len() && (0..n).all(|k| toks[i + k].norm == toks[i + n + k].norm);
        if let Some(n) = (2..=4).find(|n| same_run(*n)) { toks.drain(i..i + n); continue; }
        // A restart: what was said before the repeated verb is empty or the beginning of what follows it.
        let cut_short = |from: usize, to: usize| {
            let said: String = toks[from..to].iter().filter(|w| !has(&["the", "a", "an", "my", "up"], &w.norm)).map(|w| w.norm.as_str()).collect();
            let next: String = toks[to..].iter().skip_while(|w| has(t::VERBS, &w.norm) || has(&["the", "a", "an", "my"], &w.norm)).map(|w| w.norm.as_str()).collect();
            said.is_empty() || said.len() > 2 && next.len() > said.len() && next.starts_with(&said)
        };
        if has(t::VERBS, &toks[i].norm) && !has(t::LOOKING, &toks[i].norm) {
            if let Some(n) = (2..=4).find(|n| toks.get(i + n).is_some_and(|w| w.norm == toks[i].norm) && cut_short(i + 1, i + n)) { toks.drain(i..i + n); continue; }
            if has(&["open", "launch", "close", "start"], &toks[i].norm) && toks.len() == i + 3 && cut_short(i + 1, i + 2) && toks[i + 1].norm.len() > 2 { toks.remove(i + 1); continue; }
        }
        i += 1;
    }
}

fn strip_wrapping(mut toks: &[Tok]) -> &[Tok] {
    // "like open spotify", but not "like the video"
    let like = |toks: &[Tok]| toks.len() > 1 && toks[0].norm == "like" && has(t::VERBS, &toks[1].norm);
    while let Some(rest) = after(toks, t::LEAD).or_else(|| like(toks).then(|| &toks[1..])) { toks = rest; }
    while let Some(at) = t::TAIL.iter().find_map(|p| ends(toks, p)) { toks = &toks[..at]; }
    toks
}

fn is_verb(toks: &[Tok]) -> bool {
    toks.first().is_some_and(|w| has(t::VERBS, &w.norm) || has(t::DANGER, &w.norm) || has(t::DANGER_VERBS, &w.norm))
        // "… and use the calculator to …": with only a word behind it, it may belong to the search ("read and write hindi").
        || toks.len() > 2 && after(toks, &["use", "tell me", "write", "calculate", "work out", "compare"]).is_some()
        || toks.last().is_some_and(|w| has(&["kholo", "chalao", "karo", "dhoondo", "ruko", "dikhao", "badhao"], &w.norm))
}

/// Sounds like a quick command, but another thing is meant. The AI sees what.
fn doubtful(toks: &[Tok]) -> bool {
    let ws = words(toks);
    let any = |list: &[&str]| ws.iter().any(|w| has(list, w));
    let begins = |list: &[&str]| after(toks, list).is_some();
    begins(&["get rid of"]) && !any(&["tab", "tabs", "window"])
        || begins(&["i like", "i love"])
        || any(&["tab", "tabs"]) && any(&["mute", "unmute", "sound", "volume", "audio"])
        || any(&["code"]) && any(&["run", "check", "chalao", "dikhao"]) && !any(&["vs", "visual", "studio"])
        || any(&["scroll"]) && any(&["page"]) && ws.iter().any(|w| number(&[w]).is_some())
        || any(&["scroll"]) && any(&["where"])
        || any(&["mute"]) && any(&["next", "previous", "meeting"])
        || any(&["last", "previous"]) && ws.last() == Some(&"again")
        || matches!(ws[..], ["move", "left" | "right"] | ["take", "a", "picture"] | ["take", "picture"])
        || matches!(ws[..], ["cut", _, "video" | "out"] | ["back", "to", "back"] | ["its", "hurting"] | ["put", "it", "right"] | ["skip", _, "trick" | "truck"])
        || ws.windows(2).any(|p| p == ["can", "hear"]) && !any(&["barely", "hardly"])
        || begins(&["open", "launch", "start"]) && matches!(ws.last(), Some(&("later" | "tomorrow" | "tonight")))
}

enum Repair { Same, To(Vec<Tok>), Nothing, Unclear }

/// "open gmail no wait open youtube" keeps only the last thing that was meant.
fn self_correct(toks: &[Tok]) -> Repair {
    // "open chrome not chrome edge"
    if let Some(at) = toks.iter().position(|w| w.norm == "not").filter(|at| *at > 1) {
        let wrong = &toks[1..at];
        if is_verb(toks) && toks.len() > at + 1 + wrong.len() && words(wrong) == words(&toks[at + 1..at + 1 + wrong.len()]) {
            return Repair::To([&toks[..1], &toks[at + 1 + wrong.len()..]].concat());
        }
    }
    for at in (1..toks.len()).rev() {
        let Some(rest) = after(&toks[at..], t::CORRECTIONS) else { continue };
        // Queries often contain these words: "google how to say no".
        let one_word = t::CORRECTIONS.iter().find(|m| starts(&toks[at..], m).is_some()).is_some_and(|m| !m.contains(' '));
        if one_word && has(&["search", "google", "look", "play", "find"], &strip_wrapping(toks).first().map_or(String::new(), |w| w.norm.clone())) { continue; }
        // "no wait" also matches at its second word.
        let mut head = &toks[..at];
        while let Some(cut) = t::CORRECTIONS.iter().find_map(|m| ends(head, m)) { head = &head[..cut]; }
        if head.is_empty() { return Repair::Same; }
        let rest = strip_wrapping(rest);
        let short = is_verb(head) && head.len() <= 6;
        if rest.is_empty() { return if short { Repair::Nothing } else { Repair::Same }; }
        if is_verb(rest) { return if short { Repair::To(rest.to_vec()) } else { Repair::Unclear }; }
        if !short { return Repair::Unclear; }
        let (hw, rw) = (words(head), words(rest));
        if let Some(n) = (0..hw.len()).find(|i| number(&hw[*i..]).is_some()) && number(&rw).is_some() {
            return Repair::To([&head[..n], rest].concat());
        }
        // "volume up no down", "next tab no previous"
        for class in [&["up", "down"][..], &["left", "right"], &["next", "previous"]] {
            if has(class, rw[0]) && let Some(n) = hw.iter().rposition(|w| has(class, w)) {
                let tail = if rest.len() == 1 { &head[n + 1..] } else { &[] };
                return Repair::To([&head[..n], rest, tail].concat());
            }
        }
        let slot = ["switch to", "go to", "open", "launch", "start", "close", "minimize", "maximize", "search for", "google"].iter().find_map(|v| starts(head, v));
        return match slot { Some(n) if rest.len() <= 4 => Repair::To([&head[..n], rest].concat()), _ => Repair::Unclear };
    }
    Repair::Same
}

/// One spelling per Hindi word and one form per request: "thora", "khol dijiye", "kardo".
fn spell(toks: &mut Vec<Tok>) {
    static SPELLINGS: LazyLock<HashMap<String, &str>> = LazyLock::new(|| t::SPELLINGS.iter().map(|w| (fold(w), *w)).collect());
    static STEMS: LazyLock<Vec<(String, &str)>> = LazyLock::new(|| t::STEMS.iter().map(|(s, w)| (fold(s), *w)).collect());
    static AFTER: LazyLock<HashSet<String>> = LazyLock::new(|| t::REQUEST.iter().map(|w| fold(w)).collect());
    static WITHIN: LazyLock<HashSet<String>> = LazyLock::new(|| t::REQUEST.iter().chain(t::ENDINGS).map(|w| fold(w)).collect());
    let mut i = 0;
    while i < toks.len() {
        let f = fold(&toks[i].norm);
        let next = toks.get(i + 1).is_some_and(|w| AFTER.contains(&fold(&w.norm)));
        // The raw word stays, so that a search for it is not respelled.
        if let Some((_, w)) = STEMS.iter().find(|(s, _)| next && f == *s) { toks[i].norm = (*w).into(); toks.remove(i + 1); }
        else if let Some((_, w)) = STEMS.iter().find(|(s, _)| f.strip_prefix(s.as_str()).is_some_and(|r| WITHIN.contains(r))) { toks[i].norm = (*w).into(); }
        else if let Some(w) = SPELLINGS.get(&f) { toks[i].norm = (*w).into(); }
        i += 1;
    }
    if let Some(w) = toks.last_mut().filter(|w| w.norm == "kar") { w.norm = "karo".into(); }
}

/// Turns "chrome band karo" into "close chrome". English passes through unchanged.
fn hinglish(toks: &[Tok]) -> Vec<Tok> {
    let mut v = toks.to_vec();
    // "kholo chrome", "band karo chrome"
    if v.len() > 1 && has(&["kholo", "chalao", "dhoondo"], &v[0].norm) { v.rotate_left(1); }
    if v.len() > 2 && starts(&v, "band karo").is_some() { v.rotate_left(2); }
    if v.last().is_some_and(|w| w.norm == "chalo") { v.pop(); v.push(Tok::new("jao")); }
    if v.last().is_some_and(|w| has(&["karo", "kholo", "jao"], &w.norm)) {
        for w in ["isko", "ise", "yeh", "ye", "is", "iss"] { replace_all(&mut v, w, "this"); }
    }
    // A search is for the words as they were said: "gaane", not "song".
    let said = v.clone();
    for (from, to) in t::HINDI { replace_all(&mut v, from, to); }
    let build = |front: &[&str], rest: &[Tok]| front.iter().map(|w| Tok::new(w)).chain(rest.iter().cloned()).collect::<Vec<_>>();
    let music = |r: &[Tok]| r.last().is_some_and(|w| has(&["song", "music", "video", "songs"], &w.norm));
    let is_place = |w: &str| has(&["pe", "par", "me", "mein"], w);
    if let Some(rest) = after(&said, &["google karo"]) { return build(&["google"], rest); }
    if let Some(at) = ends(&said, "google karo") { return build(&["google"], &said[..ends(&said[..at], "ko").unwrap_or(at)]); }
    if let Some(at) = ends(&v, "band karo") {
        let rest = &v[..at];
        return match rest {
            [] => v,
            _ if rest.iter().all(|w| has(t::VOL_NOUN, &w.norm)) => build(&["mute"], &[]),
            _ if music(rest) => build(&["pause", "music"], &[]),
            _ => build(&["close"], rest),
        };
    }
    if v.len() < 2 { return v; }
    let (last, rest) = (v[v.len() - 1].norm.clone(), &v[..v.len() - 1]);
    match last.as_str() {
        "kholo" => build(&["open"], rest),
        "dikhao" => build(&["start"], rest),
        "chahiye" => build(&["i", "need"], rest),
        "chalao" | "dhoondo" => {
            let mut query = &said[..said.len() - 1];
            if let Some(at) = ends(query, "ko") { query = &query[..at]; }
            if let Some(p) = query.iter().position(|w| is_place(&w.norm)) && p > 0 && p + 1 < query.len() {
                let mut out = build(&["search"], &query[..p]);
                out.push(Tok::new("for"));
                out.extend_from_slice(&query[p + 1..]);
                return out;
            }
            // "lofi youtube pe dhoondo"
            if last == "dhoondo" && let [what @ .., site, place] = query && is_place(&place.norm) && !what.is_empty() && searchable(&site.norm).is_some() {
                let mut out = build(&["search", "for"], what);
                out.extend([Tok::new("on"), site.clone()]);
                return out;
            }
            if last == "dhoondo" { return build(&["search", "for"], query); }
            if rest[0].norm == "next" || rest[0].norm == "previous" { return rest.to_vec(); }
            if music(rest) && rest.len() == 1 { return build(&["play", "music"], &[]); }
            build(&["open"], rest)
        }
        "roko" if music(rest) => build(&["pause", "music"], &[]),
        "jao" if rest.iter().all(|w| has(&["little", "up", "down"], &w.norm)) => build(&["scroll"], rest),
        "jao" if rest.len() > 1 && is_place(&rest[rest.len() - 1].norm) => build(&["switch", "to"], &rest[..rest.len() - 1]),
        "karo" if rest.iter().all(|w| has(&["little", "up", "down", "scroll"], &w.norm)) && rest.iter().any(|w| has(&["up", "down"], &w.norm)) =>
            build(&["scroll"], &rest.iter().filter(|w| w.norm != "scroll").cloned().collect::<Vec<_>>()),
        "karo" => {
            let verb = &rest[rest.len() - 1];
            if has(&["minimize", "maximize", "mute", "unmute", "pause", "copy", "paste", "refresh", "save", "scroll", "delete", "send", "close", "open"], &verb.norm) {
                let mut out = vec![verb.clone()];
                out.extend_from_slice(&rest[..rest.len() - 1]);
                return out;
            }
            v
        }
        _ => v,
    }
}

/// Spoken or typed web address. `None` when the words are not one.
fn domain(toks: &[Tok]) -> Option<(String, bool)> {
    if let [one] = toks {
        let raw = one.raw.as_str();
        if is_web_url(raw) { return Some((raw.to_owned(), true)); }
        if raw.contains("://") || !raw.contains('.') { return None; }
    }
    let mut s = String::new();
    let (mut dots, mut spoken) = (0, false);
    // "remind me to check github.com" is a sentence, not a name.
    let name = toks.iter().position(|w| w.norm.contains('.') || w.norm == "dot").unwrap_or(toks.len());
    if name > 3 || toks[..name.min(toks.len())].iter().any(|w| toks.len() > 1 && has(&["to", "me", "my", "is", "the", "at", "for", "from", "on", "in", "of", "we", "i", "am", "use", "check", "explain", "learning", "page", "prices"], &w.norm) && !has(&["it", "me"], &toks[name - 1].norm)) { return None; }
    for w in toks {
        match w.norm.as_str() {
            "dot" => { s.push('.'); dots += 1; spoken = true; }
            "slash" => s.push('/'),
            "dash" | "hyphen" => s.push('-'),
            w => { dots += w.matches('.').count(); s.push_str(w); }
        }
    }
    // "github com"
    if dots == 0 && toks.len() > 1 && toks.last()?.norm == "com" { s.insert(s.len() - 3, '.'); dots = 1; spoken = true; }
    if dots == 0 || toks.len() > 9 { return None; }
    let (host, path) = s.split_once('/').unwrap_or((&s, ""));
    let labels: Vec<&str> = host.split('.').collect();
    let valid = labels.len() > 1 && labels.iter().all(|l| !l.is_empty() && !l.starts_with('-') && !l.ends_with('-') && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    (valid && has(t::TLDS, labels[labels.len() - 1]) && !path.contains("..")).then(|| (format!("https://{host}{}{path}", if path.is_empty() { "" } else { "/" }), !spoken))
}

fn title_case(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn key_action(combo: &str) -> Action { Action::Hotkey { keys: combo.split('+').map(String::from).collect() } }
fn scroll(ctx: &DesktopContext, dx: i32, dy: i32) -> Option<Action> {
    let (x, y) = ctx.foreground()?.rect.center();
    Some(Action::Scroll { x, y, dx, dy })
}

fn volume_label(op: VolumeOp) -> String {
    match op {
        VolumeOp::Set(n) => format!("Set volume to {n}%"),
        VolumeOp::Up(_) => "Volume up".into(), VolumeOp::Down(_) => "Volume down".into(),
        VolumeOp::Mute => "Mute".into(), VolumeOp::Unmute => "Unmute".into(), VolumeOp::ToggleMute => "Toggle mute".into(),
    }
}
fn volume(op: VolumeOp, confidence: f32, closed: bool) -> Option<Found> { act(vec![Action::Volume { op }], confidence, volume_label(op), closed) }

fn window_verb(op: WindowOp) -> &'static str {
    match op {
        WindowOp::Minimize => "Minimize", WindowOp::Maximize => "Maximize", WindowOp::Restore => "Restore",
        WindowOp::Close => "Close", WindowOp::SnapLeft => "Snap left", WindowOp::SnapRight => "Snap right",
    }
}

/// Every word must be volume talk, otherwise "mute chrome" or "spotify volume" would change the wrong thing.
fn volume_grammar(ws: &[&str]) -> Option<Found> {
    let known = |w: &str| [t::VOL_NOUN, t::VOL_UP, t::VOL_DOWN, t::SMALL, t::BIG, t::GLUE].iter().any(|l| has(l, w));
    let (mut num, mut noun, mut up, mut down, mut small, mut big, mut by) = (None, false, false, false, false, false, false);
    let mut i = 0;
    while i < ws.len() {
        // "volume two fifty" is "volume to fifty".
        if ws[i] == "two" && ws.get(i + 1) != Some(&"hundred") && number(&ws[i + 1..]).is_some() { i += 1; continue; }
        if ws[i] == "two" && ws.get(i + 1) == Some(&"hundred") { num = Some(200); i += 2; continue; }
        if let Some((n, used)) = number(&ws[i..]).filter(|_| !(ws[i] == "a")) {
            if num.is_some() { return None; }
            num = Some(n);
            i += used;
            continue;
        }
        let w = ws[i];
        if !known(w) { return None; }
        noun |= has(t::VOL_NOUN, w); up |= has(t::VOL_UP, w); down |= has(t::VOL_DOWN, w);
        small |= has(t::SMALL, w); big |= has(t::BIG, w); by |= w == "by";
        i += 1;
    }
    let turn_it = ws.contains(&"it") && ["turn", "crank", "bump"].iter().any(|v| ws.contains(v));
    // "a little louder" can only be about sound; "it is much louder" is a remark.
    noun |= ws.iter().any(|w| has(&["louder", "quieter", "softer"], w));
    if ws.contains(&"is") || !noun && !turn_it || up && down { return None; }
    let to = ws.iter().any(|w| matches!(*w, "to" | "at" | "too" | "two" | "pe" | "par"));
    if let Some(n) = num {
        if n > 100 { return ask("Volume goes from 0 to 100. Which level?", vec!["Set volume to 50".into(), "Set volume to 100".into()]); }
        let n = n as u8;
        let op = if (up || down) && (by || !to) && !matches!(n, 0 | 100) { if up { VolumeOp::Up(n) } else { VolumeOp::Down(n) } } else { VolumeOp::Set(n) };
        // "fifty" may become "fifty five".
        let closed = n == 100 || !n.is_multiple_of(10) || matches!(ws.last(), Some(&("percent" | "half" | "karo")));
        return volume(op, 0.97, closed);
    }
    if !up && !down { return None; }
    if matches!(ws.last(), Some(&("to" | "by" | "at" | "a"))) { return found(Resolution::Nothing, false); }
    let step = if small { 5 } else if big { 25 } else { 10 };
    volume(if up { VolumeOp::Up(step) } else { VolumeOp::Down(step) }, 0.97, true)
}

/// Said the way the volume is, so it is read the same way.
fn brightness_grammar(ws: &[&str]) -> Option<Found> {
    let of_screen = ws.iter().any(|w| has(&["screen", "display"], w));
    if !ws.contains(&"brightness") && !of_screen { return None; }
    let like: Vec<&str> = ws.iter().filter(|w| !has(&["screen", "display", "laptop", "ki", "ka", "ko"], w)).map(|w| match *w {
        "brightness" => "volume", "brighter" | "brighten" => "louder", "dimmer" | "darker" | "dim" => "quieter", w => w,
    }).collect();
    // "Turn the screen up" says neither what nor how.
    if like[..] == ws.iter().copied().filter(|w| like.contains(w)).collect::<Vec<_>>()[..] { return None; }
    let mut f = volume_grammar(&like)?;
    match &mut f.res {
        Resolution::Act { actions, label, .. } => {
            let Some(Action::Volume { op }) = actions.first().cloned() else { return None };
            *actions = vec![Action::Brightness { op }];
            *label = volume_label(op).replace("Volume", "Brightness").replace("volume", "brightness");
        }
        Resolution::Clarify { .. } => return ask("Brightness goes from 0 to 100. Which level?", vec!["Set brightness to 50".into(), "Set brightness to 100".into()]),
        _ => {}
    }
    Some(f)
}
fn brightness(op: VolumeOp, confidence: f32, closed: bool) -> Option<Found> {
    act(vec![Action::Brightness { op }], confidence, if matches!(op, VolumeOp::Up(_)) { "Brightness up" } else { "Brightness down" }, closed)
}

fn scroll_grammar(ws: &[&str], ctx: &DesktopContext) -> Option<Found> {
    if !ws.contains(&"scroll") && !ws.starts_with(&["keep", "scrolling"]) { return None; }
    let (mut dx, mut dy, mut times, mut size) = (0, 0, 1, NOTCHES);
    let mut i = 0;
    while i < ws.len() {
        match ws[i] {
            "down" => dy = 1, "up" => dy = -1, "left" => dx = -1, "right" => dx = 1,
            "little" | "bit" | "slightly" | "tiny" => size = 2,
            "lot" | "way" => size = 15,
            "scroll" | "back" | "keep" | "scrolling" | "some" | "the" | "a" | "this" | "page" | "karo" | "more" | "further" | "please" | "times" | "just" | "to" | "it" => {}
            _ => { let (n, used) = number(&ws[i..])?; times = n.clamp(1, 10) as i32; i += used; continue; }
        }
        i += 1;
    }
    // "scroll a bit"
    if dx == 0 && dy == 0 && size != NOTCHES { return act(vec![scroll(ctx, 0, size)?], 0.9, "Scroll down", false); }
    if dx == 0 && dy == 0 { return found(Resolution::Nothing, false); }
    act(vec![scroll(ctx, dx * size * times, dy * size * times)?], 0.97, if dy < 0 { "Scroll up" } else if dy > 0 { "Scroll down" } else { "Scroll sideways" }, true)
}

/// "press control shift t". Keys that submit, delete or reach the system are left to Claude and the policy.
fn press(ws: &[&str]) -> Option<Found> {
    let mut keys: Vec<String> = Vec::new();
    let mut said = &ws[(ws[0] == "press") as usize..];
    // "ctrl z dabao"
    while let [rest @ .., "dabao" | "karo" | "press"] = said { said = rest; }
    for w in said {
        let k = match *w {
            "control" | "ctrl" => "ctrl", "alt" => "alt", "shift" => "shift", "escape" | "esc" => "escape", "tab" => "tab", "home" => "home", "end" => "end",
            "the" | "key" | "plus" | "and" => continue,
            f if f.len() > 1 && f.starts_with('f') && f[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)) => f,
            c if c.len() == 1 && c.as_bytes()[0].is_ascii_alphanumeric() => c,
            _ => return None,
        };
        keys.push(k.into());
    }
    let is_mod = |k: &String| matches!(k.as_str(), "ctrl" | "alt" | "shift");
    let combo = keys.join("+");
    let letters = keys.iter().filter(|k| !is_mod(k)).count();
    if letters != 1 || is_mod(keys.last()?) || matches!(combo.as_str(), "alt+f4" | "ctrl+d" | "ctrl+f4") { return None; }
    act(vec![Action::Hotkey { keys }], 0.95, format!("Press {combo}"), false)
}

/// `D:\\Some folder`, as it is typed. Only a folder that is there; a file may be a program.
fn folder_at(text: &str) -> Option<Found> {
    let mut rest = text.trim();
    for p in ["please ", "open ", "go to ", "show me ", "show ", "the ", "folder "] { if rest.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p)) { rest = rest[p.len()..].trim_start(); } }
    for p in [" kholo", " khol do", " folder", " please"] { if let Some(at) = rest.len().checked_sub(p.len()) && rest.get(at..).is_some_and(|s| s.eq_ignore_ascii_case(p)) { rest = rest[..at].trim_end(); } }
    let path = rest.trim_matches('"');
    let on_a_drive = matches!(path.as_bytes(), [d, b':', b'\\' | b'/', ..] if d.is_ascii_alphabetic());
    if !on_a_drive || !std::path::Path::new(path).is_dir() { return None; }
    act(vec![Action::OpenPath { path: path.to_owned() }], 1.0, format!("Open {path}"), false)
}

/// Something that a well-known site shows at an address of its own: a way on Google Maps, an article of Wikipedia.
fn page_of_a_site(toks: &[Tok]) -> Option<Found> {
    let asked = after(toks, &["open", "launch", "go to", "show me", "show", "start", "give me", "get me", "get"]);
    let rest = asked.unwrap_or(toks);
    let rest = after(rest, &["the", "a"]).unwrap_or(rest);
    let clear = |q: &[Tok]| (1..=5).contains(&q.len()) && !q.iter().any(|w| has(t::POINTING, &w.norm) || has(t::NEGATION, &w.norm)
        || has(&["by", "via", "avoid", "avoiding", "here", "home", "work", "office", "ghar", "yaha", "yahan", "me", "mera", "page", "article", "to", "from", "se"], &w.norm));
    let find = |w: &str| rest.iter().position(|t| t.norm == w);

    let way = match after(rest, &["way from", "directions from", "direction from", "route from"]) {
        Some(r) => {
            let r = &r[..["on google maps", "in google maps", "on maps"].iter().find_map(|p| ends(r, p)).unwrap_or(r.len())];
            r.iter().position(|w| w.norm == "to").map(|at| (&r[..at], &r[at + 1..]))
        }
        // "delhi se agra ka rasta"
        None => find("se").zip(ends(rest, "ka rasta").or_else(|| ends(rest, "ka raasta")).or_else(|| ends(rest, "ka route"))).filter(|(se, end)| se < end)
            .map(|(se, end)| (&rest[..se], &rest[se + 1..ends(&rest[..end], "tak").unwrap_or(end)])),
    };
    if let Some((from, to)) = way.filter(|(from, to)| clear(from) && clear(to)) {
        let (from, to) = (join_raw(from), join_raw(to));
        return act(vec![Action::OpenUrl { url: format!("https://www.google.com/maps/dir/{}/{}", encode(&from), encode(&to)) }], 0.95, format!("Show the way from {from} to {to}"), false);
    }

    let topic = after(rest, &["wikipedia article about", "wikipedia article on", "wikipedia article for", "wikipedia page about", "wikipedia page on", "wikipedia page for", "wikipedia page of"]).or_else(|| {
        let end = ["ka article", "ka page", "wala article", "wala page"].iter().find_map(|p| ends(rest, p))?;
        after(&rest[..end], &["wikipedia pe", "wikipedia par", "wikipedia me", "wikipedia mein"])
    }).or_else(|| {
        let end = ["on wikipedia", "ka wikipedia article", "ka wikipedia page"].iter().find_map(|p| ends(rest, p)).filter(|_| asked.is_some())?;
        Some(after(&rest[..end], &["article about", "article on", "page about"]).unwrap_or(&rest[..end]))
    })?;
    let topic = after(topic, &["the"]).unwrap_or(topic);
    if !clear(topic) { return None; }
    let site = t::SITES.iter().find(|s| s.0 == "Wikipedia")?;
    let topic = join_raw(topic);
    act(vec![Action::OpenUrl { url: format!("{}{}", site.2, encode(&topic)) }], 0.95, format!("Search Wikipedia for {topic}"), false)
}

/// The browser's own search field, for a word that must stand there just so.
fn find_on_page(q: &[Tok], cx: Cx) -> Option<Found> {
    let front = cx.ctx.foreground().is_some_and(|w| !w.app.is_empty()) && browser_in_front(cx.ctx);
    if !front || q.is_empty() || q.len() > 3 || q.iter().any(|w| has(t::NOT_A_WORD, &w.norm) || has(t::DANGER, &w.norm)) { return None; }
    let text = join_raw(q);
    act(vec![key_action("ctrl+f"), Action::TypeText { text: text.clone() }], 0.93, format!("Find {text} on this page"), false)
}

/// "left", "up", "jump": in the middle of steering something with the arrow keys, one word is one press.
fn steer(toks: &[Tok], recent: &Recent) -> Option<Found> {
    let [way] = after(toks, &["go", "move", "turn"]).unwrap_or(toks) else { return None };
    // Games jump with the space bar.
    let space = [key_action("space")];
    if !recent.fresh().is_some_and(|a| is_arrow(a) || a == space) { return None; }
    let press = [key_action(if way.norm == "jump" { "space" } else { &way.norm })];
    if !is_arrow(&press) && press != space { return None; }
    act(press.to_vec(), 1.0, format!("Press {}", way.norm), false)
}
/// A single press of an arrow key, which can neither send nor confirm anything.
pub fn is_arrow(actions: &[Action]) -> bool { matches!(actions, [Action::Hotkey { keys }] if matches!(keys.as_slice(), [k] if has(&["left", "right", "up", "down"], &k.to_lowercase()))) }

/// The volume to go back to, if the history says what it was.
fn volume_before(recent: &Recent) -> Option<VolumeOp> {
    let ops: Vec<VolumeOp> = recent.0.iter().flat_map(|r| &r.actions).filter_map(|a| match a { Action::Volume { op } => Some(*op), _ => None }).collect();
    let (last, before) = ops.split_last()?;
    Some(match last {
        VolumeOp::Up(n) => VolumeOp::Down(*n),
        VolumeOp::Down(n) => VolumeOp::Up(*n),
        VolumeOp::Mute => VolumeOp::Unmute,
        VolumeOp::Unmute => VolumeOp::Mute,
        VolumeOp::ToggleMute => VolumeOp::ToggleMute,
        VolumeOp::Set(_) => {
            let mut level = None;
            for op in before {
                match op {
                    VolumeOp::Set(n) => level = Some(*n),
                    VolumeOp::Up(n) => level = level.map(|l: u8| l.saturating_add(*n).min(100)),
                    VolumeOp::Down(n) => level = level.map(|l: u8| l.saturating_sub(*n)),
                    _ => {}
                }
            }
            VolumeOp::Set(level?)
        }
    })
}

/// The way back from an action. `None` when there is no single one.
fn reverse(a: &Action, ctx: &DesktopContext) -> Option<Action> {
    Some(match a {
        Action::OpenUrl { .. } => key_action("alt+left"),
        Action::LaunchApp { .. } | Action::OpenPath { .. } | Action::FocusWindow { .. } | Action::PreviousWindow => Action::PreviousWindow,
        Action::Window { op: WindowOp::Minimize | WindowOp::Maximize | WindowOp::SnapLeft | WindowOp::SnapRight, hwnd: Some(h) } => Action::Window { op: WindowOp::Restore, hwnd: Some(*h) },
        Action::Scroll { dx, dy, .. } => scroll(ctx, -dx, -dy)?,
        Action::Brightness { op: VolumeOp::Up(n) } => Action::Brightness { op: VolumeOp::Down(*n) },
        Action::Brightness { op: VolumeOp::Down(n) } => Action::Brightness { op: VolumeOp::Up(*n) },
        Action::Media { op } => Action::Media { op: match op {
            MediaOp::Next => MediaOp::Previous, MediaOp::Previous => MediaOp::Next, MediaOp::Pause => MediaOp::Play, MediaOp::Play => MediaOp::Pause, MediaOp::PlayPause => MediaOp::PlayPause, MediaOp::Stop => MediaOp::Play,
        } },
        Action::TypeText { .. } => key_action("ctrl+z"),
        Action::Hotkey { keys } => {
            let combo = keys.join("+");
            let pairs = [("ctrl+tab", "ctrl+shift+tab"), ("alt+left", "alt+right"), ("ctrl+plus", "ctrl+minus"), ("ctrl+w", "ctrl+shift+t"), ("f11", "f11"), ("win+d", "win+d"), ("ctrl+z", "ctrl+y"), ("ctrl+v", "ctrl+z"), ("ctrl+x", "ctrl+z"), ("alt+up", "alt+left"),
                // In a folder ctrl+z would take back a moved file. Large icons and details.
                ("ctrl+shift+2", "ctrl+shift+6")];
            key_action(pairs.iter().find_map(|(a, b)| if combo == *a { Some(*b) } else if combo == *b && !matches!(*a, "ctrl+w" | "ctrl+v" | "ctrl+x") { Some(*a) } else { None })?)
        }
        _ => return None,
    })
}

fn perform(what: Do, confidence: f32, closed: bool, ctx: &DesktopContext, recent: &Recent) -> Option<Found> {
    let last = recent.0.last();
    match what {
        Do::In(_, apps) if !ctx.foreground().is_some_and(|w| has(apps, &w.app)) => None,
        Do::Slides(_, running) if !ctx.foreground().is_some_and(|w| w.app == "powerpnt" && w.title.to_lowercase().contains("slide show") == running) => None,
        Do::Key(k) | Do::In(k, _) | Do::Slides(k, _) => {
            let label = t::PHRASES.iter().find(|p| p.1 == what).map(|p| title_case(p.0.split('|').next().unwrap_or(k))).unwrap_or_default();
            act(vec![key_action(k)], confidence, label, closed)
        }
        Do::Letters(_) if ctx.foreground().is_some_and(|w| has(&["winword", "powerpnt", "excel"], &w.app)) => None,
        Do::Letters(key) => act(vec![key_action(key)], confidence, if key == "ctrl+plus" { "Zoom in" } else { "Zoom out" }, closed),
        Do::Video(key, elsewhere) => {
            let key = if site_in_front(ctx).is_some_and(|s| s.0 == "YouTube") { Some(key) } else { elsewhere }?;
            act(vec![key_action(key)], confidence, match what { Do::Video("l", _) => "Skip ahead", Do::Video("j", _) => "Skip back", Do::Video("escape", _) => "Exit full screen", _ => "Full screen" }, closed)
        }
        Do::Media(op) => act(vec![Action::Media { op }], confidence, match op {
            MediaOp::Play => "Play", MediaOp::Pause => "Pause the music", MediaOp::PlayPause => "Play or pause",
            MediaOp::Next => "Next track", MediaOp::Previous => "Previous track", MediaOp::Stop => "Stop the music",
        }, closed),
        Do::Vol(op) => volume(op, confidence, closed),
        Do::Win(op) => act(vec![Action::Window { op, hwnd: ctx.foreground().map(|w| w.hwnd) }], confidence, format!("{} this window", window_verb(op)), closed),
        Do::Ctl(control) => found(Resolution::Control { control }, closed),
        Do::Previous => act(vec![Action::PreviousWindow], confidence, "Previous window", closed),
        Do::Scroll(n) => act(vec![scroll(ctx, 0, n)?], confidence, if n > 0 { "Scroll down" } else { "Scroll up" }, closed),
        Do::Claude => None,
        Do::Noise => found(Resolution::Nothing, false),
        Do::Undo if matches!(last.map(|l| l.actions.as_slice()), Some([Action::Volume { .. }])) => perform(Do::UndoVolume, confidence, closed, ctx, recent),
        Do::Undo | Do::Regret if matches!(recent.fresh(), Some([Action::Volume { .. }])) => perform(Do::UndoVolume, confidence, closed, ctx, recent),
        Do::Undo | Do::Regret if let Some([a]) = recent.fresh() && let Some(back) = reverse(a, ctx) => act(vec![back], confidence, "Undo", closed),
        Do::Undo | Do::Regret if matches!(recent.fresh(), Some([Action::Brightness { .. }])) => ask("What should the brightness be?", [30, 50, 100].map(|n| format!("Set brightness to {n}")).to_vec()),
        // Nothing to take back: a remark, or something only Claude can put right.
        Do::Regret => None,
        Do::Back => match recent.fresh() {
            Some([Action::LaunchApp { .. } | Action::OpenPath { .. } | Action::FocusWindow { .. } | Action::PreviousWindow]) => act(vec![Action::PreviousWindow], confidence, "Previous window", closed),
            _ => act(vec![key_action("alt+left")], confidence, "Go back", closed),
        },
        Do::KeepScrolling => {
            let (dx, dy) = match last.map(|l| l.actions.as_slice()) { Some([Action::Scroll { dx, dy, .. }]) => (dx.signum(), dy.signum()), _ => (0, 1) };
            act(vec![scroll(ctx, dx * NOTCHES, dy * NOTCHES)?], confidence, "Keep scrolling", closed)
        }
        Do::Undo => act(vec![key_action("ctrl+z")], confidence, "Undo", closed),
        Do::UndoVolume => match volume_before(recent) {
            Some(op) => volume(op, confidence, closed),
            None => ask("What should the volume be?", [30, 50, 70].map(|n| format!("Set volume to {n}")).to_vec()),
        },
        Do::Again => {
            let l = last?;
            let safe = l.actions.iter().all(|a| !matches!(a, Action::Window { op: WindowOp::Close, .. } | Action::TypeText { .. } | Action::DeletePath { .. }
                | Action::MovePath { .. } | Action::CopyPath { .. } | Action::ConvertFile { .. } | Action::Click { .. } | Action::InvokeElement { .. } | Action::SetElementText { .. } | Action::Drag { .. }))
                && !l.actions.contains(&key_action("ctrl+w"));
            if safe { act(l.actions.clone(), confidence, l.label.clone(), closed) } else { None }
        }
        Do::More | Do::Less => {
            let sign = if what == Do::More { 1 } else { -1 };
            match last?.actions.as_slice() {
                [Action::Volume { op: VolumeOp::Up(_) }] => volume(if sign > 0 { VolumeOp::Up(5) } else { VolumeOp::Down(5) }, confidence, closed),
                [Action::Volume { op: VolumeOp::Down(_) }] => volume(if sign > 0 { VolumeOp::Down(5) } else { VolumeOp::Up(5) }, confidence, closed),
                [Action::Brightness { op: VolumeOp::Up(_) }] => brightness(if sign > 0 { VolumeOp::Up(10) } else { VolumeOp::Down(10) }, confidence, closed),
                [Action::Brightness { op: VolumeOp::Down(_) }] => brightness(if sign > 0 { VolumeOp::Down(10) } else { VolumeOp::Up(10) }, confidence, closed),
                [Action::Volume { .. }] => ask("Louder or quieter?", vec!["Volume up".into(), "Volume down".into()]),
                [Action::Scroll { dx, dy, .. }] => {
                    let step = |d: i32| d.signum() * sign * NOTCHES;
                    act(vec![scroll(ctx, step(*dx), step(*dy))?], confidence, "Scroll", closed)
                }
                [a @ Action::Hotkey { keys }] if sign > 0 && matches!(keys.join("+").as_str(), "ctrl+plus" | "ctrl+minus" | "ctrl+tab" | "ctrl+shift+tab" | "alt+left" | "alt+right") => act(vec![a.clone()], confidence, last?.label.clone(), closed),
                [a @ Action::Media { op: MediaOp::Next | MediaOp::Previous }] if sign > 0 => act(vec![a.clone()], confidence, last?.label.clone(), closed),
                _ => None,
            }
        }
        Do::Other => {
            if let Some(Action::FocusWindow { hwnd, .. }) = last?.actions.last()
                && let Some(app) = ctx.windows.iter().find(|w| w.hwnd == *hwnd).map(|w| &w.app)
                && let Some(w) = ctx.windows.iter().find(|w| w.hwnd != *hwnd && w.app == *app) {
                return act(vec![Action::FocusWindow { hwnd: w.hwnd, title: w.title.clone() }], confidence, format!("Switch to {}", w.title), closed);
            }
            act(vec![Action::PreviousWindow], confidence, "Previous window", closed)
        }
    }
}

/// "Save" and "it" may be about a page or what was just talked of, so they are for the AI, as is anything more.
/// "convert this pdf to word", "turn these pictures into a pdf", "convert the pdf I downloaded today to word".
fn convert(ws: &[&str]) -> Option<Found> {
    let ([verb, rest @ ..], mut latest) = (ws, false) else { return None };
    let at = rest.iter().rposition(|w| has(&["to", "into", "as"], w))?;
    let (what, mut target) = (&rest[..at], &rest[at + 1..]);
    if !has(&["convert", "turn", "change", "export"], verb) { return None; }
    while let [w, r @ ..] = target && has(&["a", "an", "the", "one", "microsoft"], w) { target = r; }
    if let [r @ .., w] = target && !r.is_empty() && has(&["file", "files", "document", "doc", "format", "picture", "image"], w) { target = r; }
    let to = match target {
        ["word" | "docx" | "doc"] => FileKind::Docx, ["pdf" | "pdfs"] => FileKind::Pdf, ["text" | "txt"] | ["plain", "text"] => FileKind::Txt,
        ["png" | "pngs" | "picture" | "pictures" | "image" | "images"] => FileKind::Png, ["jpg" | "jpeg" | "jpgs"] => FileKind::Jpg, _ => return None,
    };
    let mut what = what;
    if let Some(at) = what.windows(2).position(|w| w == ["i", "downloaded"] || w == ["ive", "downloaded"] || w == ["i", "just"]) {
        if !matches!(what[at + 1..], ["downloaded"] | ["downloaded", "today" | "last"] | ["downloaded", "just", "now"] | ["just", "downloaded"]) { return None; }
        (what, latest) = (&what[..at], true);
    }
    if let [a, w, r @ ..] = what && has(&["the", "my"], a) && has(&["latest", "newest", "last"], w) { if r.last() == Some(&"download") || !latest && r.len() != 1 { return None; } latest = true; what = r; }
    while let [w, r @ ..] = what && !r.is_empty() && has(&["this", "that", "these", "the", "my", "selected", "open", "current"], w) { what = r; }
    let ending = match what {
        ["pdf"] => Some("pdf"), ["word", "document" | "file"] | ["document"] => Some("docx"), ["excel", "file" | "sheet"] | ["spreadsheet"] => Some("xlsx"), ["presentation"] | ["powerpoint"] => Some("pptx"),
        ["this" | "that" | "these" | "file" | "files" | "pdfs" | "documents" | "picture" | "pictures" | "image" | "images" | "photo" | "photos" | "png" | "jpg" | "sheet" | "slides"] => None, _ => return None,
    };
    let paths = if latest { vec![dirs::download_dir()?.join(format!("*.{}", ending?)).to_string_lossy().into_owned()] } else { vec![] };
    act(vec![Action::ConvertFile { paths, to }], 0.95, format!("Convert to {}", to.ending()), false)
}

fn escalate(toks: &[Tok]) -> Resolution { Resolution::Escalate { text: join_raw(toks) } }

/// Shorter forms people use for an installed app: "Microsoft Word" -> "Word", "Adobe Photoshop 2024" -> "Photoshop".
fn short_name(name: &str) -> String {
    let n = norm(name);
    let mut ws: Vec<&str> = n.split(' ').collect();
    while ws.len() > 1 && (has(t::VENDORS, ws[0])) { ws.remove(0); }
    while ws.len() > 1 && ws.last().is_some_and(|w| has(&["desktop", "app", "x64", "bit", "workplace", "classic", "new", "beta", "preview"], w) || w.chars().all(|c| c.is_ascii_digit() || c == '.')) { ws.pop(); }
    ws.join(" ")
}

impl Brain {
    pub fn new(memory: &MemorySnapshot) -> Self {
        LazyLock::force(&PHRASES); // build the table here, not during the first command
        let mut names = Vec::new();
        let mut add = |text: &str, display: &str, goal: Goal, weight| names.push(Name { key: Key::new(text), display: display.into(), goal, weight });
        // Memory first: on a tie the user's own names win.
        for (k, v) in &memory.aliases { add(k, k, Goal::Say(v.clone()), 1.0); }
        for (k, v) in memory.websites.iter().filter(|w| is_web_url(&w.1)) { add(k, k, Goal::Url(v.trim().into()), 1.0); }
        for (n, url, _) in t::SITES {
            let first = n.split('|').next().unwrap_or(n);
            for alias in n.split('|') { add(alias, first, Goal::Url((*url).into()), 1.0); }
        }
        for f in t::FOLDERS {
            // Bare "music" and "home" mean other things.
            if !matches!(*f, "music" | "home") { add(f, &title_case(f), Goal::Folder(f), 1.0); }
            for form in [format!("{f} folder"), format!("folder {f}")] { add(&form, &title_case(f), Goal::Folder(f), 1.0); }
        }
        let brain = Self {
            apps: Vec::new(), app_names: Vec::new(), names,
            vocabulary: memory.vocabulary.iter().filter(|v| v.chars().count() > 3).map(|v| (Key::new(v), v.clone())).collect(),
            corrections: memory.corrections.iter().map(|(k, v)| (norm(k), v.clone())).filter(|c| !c.0.is_empty()).collect(),
            workflows: memory.workflows.iter().map(|(n, _)| (Key::new(n), n.clone())).collect(),
            amazon: "com",
        };
        brain.is_complete("क्रोम paws the musik"); // builds the remaining tables too
        brain
    }

    /// Opens the shop of this country ("IN"), not the American one. An address the user says in full stays as it is.
    pub fn set_country(&mut self, code: &str) {
        self.amazon = t::AMAZON.iter().find(|a| a.0 == code).map_or("com", |a| a.1);
        let home = self.at_home("https://www.amazon.com");
        for n in &mut self.names { if let Goal::Url(u) = &mut n.goal && u == "https://www.amazon.com" { u.clone_from(&home); } }
    }
    pub fn amazon(&self) -> String { format!("amazon.{}", self.amazon) }
    fn at_home(&self, address: &str) -> String {
        const AMERICA: &str = "https://www.amazon.com";
        address.strip_prefix(AMERICA).map_or_else(|| address.into(), |rest| format!("https://www.amazon.{}{rest}", self.amazon))
    }
    pub fn set_apps(&mut self, apps: &[AppEntry]) {
        let mut seen = HashSet::new();
        // Chrome puts shortcuts to sites into the Start menu. The site itself is found in a tab that is open already.
        let site = |a: &AppEntry| a.id.contains("._crx_") && { let name = norm(&a.name); self.names.iter().any(|n| matches!(n.goal, Goal::Url(_)) && n.key.text == name) };
        self.apps = apps.iter().filter(|a| !site(a) && seen.insert(a.name.to_lowercase())).cloned().collect();
        self.app_names.clear();
        for (i, a) in self.apps.iter().enumerate() {
            let full = norm(&a.name);
            let short = short_name(&a.name);
            let mut add = |text: &str, weight| if !text.is_empty() {
                self.app_names.push(Name { key: Key::new(text), display: a.name.clone(), goal: Goal::App(i), weight });
            };
            add(&full, 1.0);
            if short != full { add(&short, 0.98); }
            for alias in &a.aliases { add(alias, 0.98); }
            for (nick, _) in t::NICKNAMES.iter().filter(|(_, n)| *n == full || *n == short) { add(nick, 0.98); }
            // "visual" or "adobe" alone: enough to act on when only one app matches.
            let ws: Vec<&str> = full.split(' ').collect();
            for n in 1..ws.len() { add(&ws[..n].join(" "), PREFIX); }
        }
    }

    /// Best score per goal, best first.
    fn lookup<'a>(&'a self, list: &'a [Name], target: &str) -> Vec<(f32, &'a Name)> {
        let key = Key::new(target);
        let mut hits: Vec<(f32, &Name)> = list.iter()
            // First words alone ("windows" for Windows Terminal) must be exact, or "open the window" would match.
            .filter(|n| n.weight != PREFIX || n.key.compact == key.compact)
            .map(|n| (key.similarity(&n.key) * n.weight, n)).filter(|(s, _)| *s >= ASK).collect();
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out: Vec<(f32, &Name)> = Vec::new();
        for h in hits { if !out.iter().any(|o| o.1.goal == h.1.goal) { out.push(h); } }
        out
    }

    fn longer_name_exists(&self, target: &str, goal: &Goal) -> bool {
        let compact: String = target.split(' ').collect();
        let extends = |k: &Key| k.compact.len() > compact.len() && k.compact.starts_with(&compact);
        self.names.iter().chain(&self.app_names).any(|n| n.goal != *goal && extends(&n.key)) || self.workflows.iter().any(|w| extends(&w.0))
    }

    fn folder(name: &str) -> Option<Action> {
        let p = match name {
            "downloads" => dirs::download_dir(), "documents" => dirs::document_dir(), "desktop" => dirs::desktop_dir(), "pictures" => dirs::picture_dir(),
            "videos" => dirs::video_dir(), "music" => dirs::audio_dir(), _ => dirs::home_dir(),
        }?;
        Some(Action::OpenPath { path: p.to_string_lossy().into_owned() })
    }

    /// `least` is the score needed to act.
    fn open(&self, target: &[Tok], least: f32, cx: Cx) -> Option<Found> {
        let (target, new_tab) = without(target, t::NEW_TAB_FIRST, t::NEW_TAB_LAST);
        let mut found = self.open_named(target, least, cx)?;
        if new_tab && let Resolution::Act { actions, .. } = &mut found.res && let [Action::OpenUrl { url }] = actions.as_mut_slice() {
            // With the empty fragment it is no longer just the site, so an open tab of it does not do.
            if browser_in_front(cx.ctx) { actions.insert(0, key_action("ctrl+t")); } else if !url.contains('#') { url.push('#'); }
        }
        Some(found)
    }
    fn open_named(&self, mut target: &[Tok], least: f32, cx: Cx) -> Option<Found> {
        while let Some(at) = ["in the browser", "in my browser", "in browser", "on my computer", "again"].iter().find_map(|p| ends(target, p)) { target = &target[..at]; }
        if let Some(v) = self.alias(&join(target)) {
            if cx.depth > 0 { return None; }
            let v = tokenize(v);
            return self.open(&v, least, cx.deeper()).or_else(|| self.whole(v, cx.deeper()));
        }
        // "open archive.org website"
        let address = ["website", "web site", "site"].iter().find_map(|p| ends(target, p)).map_or(target, |at| &target[..at]);
        if let Some((url, literal)) = domain(address) {
            // "read it dot com": a spoken host that sounds like a known site is that site.
            if !literal && !url.trim_start_matches("https://").contains('/') {
                let host = Key::new(url.trim_start_matches("https://").rsplit_once('.').map_or("", |h| h.0));
                if let Some(n) = self.names.iter().find(|n| matches!(&n.goal, Goal::Url(u) if u.ends_with(".com")) && n.key.similarity(&host) >= 0.8 && n.key.same_sound(&host)) {
                    let Goal::Url(u) = &n.goal else { unreachable!() };
                    return act(vec![Action::OpenUrl { url: u.clone() }], 0.95, format!("Open {}", n.display), false);
                }
            }
            let label = format!("Open {}", url.trim_start_matches("https://").split(['?', '#']).next().unwrap_or_default());
            return act(vec![Action::OpenUrl { url }], 0.97, label, false);
        }
        while let Some(rest) = after(target, &["up", "the", "my", "a", "an", "me", "like", "you know"]) { target = rest; }
        // "open D drive", but not "a drive"
        if let [one, two] = target && let Some(d) = [(one, two), (two, one)].into_iter().find(|(d, w)| w.norm == "drive" && matches!(d.norm.as_bytes(), [b'c'..=b'z'])).map(|p| p.0.norm.to_uppercase()) {
            return act(vec![Action::OpenPath { path: format!("{d}:\\") }], 0.97, format!("Open drive {d}"), false);
        }
        let (mut web, mut app) = (false, false);
        while let Some(at) = ["website", "web site", "webpage", "web page", "site"].iter().find_map(|p| ends(target, p)) { target = &target[..at]; web = true; }
        while let Some(at) = ["app", "application", "program", "software"].iter().find_map(|p| ends(target, p)) { target = &target[..at]; app = true; }
        // "the settings menu", "that notepad thing", "chrome browser", but "Brave Browser" is a full name.
        if let Some(at) = ["menu", "thing", "browser"].iter().find_map(|p| ends(target, p)).filter(|at| *at > 0) && { let full = join(target); !self.app_names.iter().any(|n| n.key.text == full) } {
            target = after(&target[..at], &["that", "this"]).unwrap_or(&target[..at]);
        }
        if target.is_empty() { return found(Resolution::Nothing, false); }
        if target.len() > 6 { return None; }
        let text = join(target);
        // Not File Explorer. "Open the video" means one on the screen, not the folder or the app for all of them.
        if text == "file" || has(&["video", "photo", "picture", "document", "thread", "download"], &text) { return None; }

        let apps = if web { Vec::new() } else { self.lookup(&self.app_names, &text) };
        let sites = if app { Vec::new() } else { self.lookup(&self.names, &text) };
        let score = |v: &Vec<(f32, &Name)>| v.first().map_or(0.0, |h| h.0);
        // An installed app beats a site with the same name.
        let hits = if score(&apps) > 0.0 && score(&apps) + 0.05 >= score(&sites) { &apps } else { &sites };
        let hit = hits.first().copied();
        if matches!(text.as_str(), "mail" | "email" | "emails" | "mails" | "inbox") && hit.is_none_or(|h| h.0 < 0.98) {
            return ask("Which mail?", vec!["Open Gmail".into(), "Open Outlook".into()]);
        }
        let (best, name) = hit?;
        let rivals: Vec<&&Name> = hits.iter().filter(|h| h.0 > best - MARGIN).map(|h| &h.1).collect();
        if best < 1.0 && rivals.len() > 1 {
            return ask("Which one?", rivals.iter().take(5).map(|n| format!("Open {}", n.display)).collect());
        }
        if best < least {
            return if least > ACT { None } else { ask(format!("Did you mean {}?", name.display), vec![format!("Open {}", name.display)]) };
        }
        let closed = best >= 0.98 && !self.longer_name_exists(&text, &name.goal);
        let action = match &name.goal {
            Goal::App(i) => Action::LaunchApp { app_id: self.apps[*i].id.clone(), name: self.apps[*i].name.clone() },
            Goal::Url(url) => Action::OpenUrl { url: url.clone() },
            Goal::Folder(f) => Self::folder(f)?,
            Goal::Say(_) => return None,
        };
        act(vec![action], best, format!("Open {}", name.display), closed)
    }

    /// "i need the calculator". People need words, photos and teams too, so a name that is also a word is a question.
    fn want(&self, what: &[Tok], cx: Cx) -> Option<Found> {
        let phrase = canon(&words(what));
        // "i want the next one" is not about music.
        if (phrase.contains(' ') || phrase == "screenshot") && phrase != "next one" && let Some(d @ (Do::Key(_) | Do::Media(_))) = PHRASES.exact.get(&phrase) { return perform(*d, 0.95, false, cx.ctx, cx.recent); }
        let Found { res: Resolution::Act { actions, confidence, label, .. }, .. } = self.open(what, 0.97, cx)? else { return None };
        let name = join(after(what, &["the", "my", "a", "an", "some"]).unwrap_or(what));
        if has(t::ORDINARY, &name) { return ask(format!("{label}?"), vec![label]); }
        act(actions, confidence, label, false)
    }

    /// Reads unknown words as the command words they sound like: "paws the music", "mini mice slack".
    /// Used only when nothing else fits. The result must then be a complete command, and a harmless one.
    fn misheard(&self, said: &[Tok], cx: Cx) -> Option<Found> {
        static SOUNDS: LazyLock<Vec<Key>> = LazyLock::new(|| t::SOUNDS.iter().map(|w| Key::new(w)).collect());
        static RISKY: LazyLock<Vec<Key>> = LazyLock::new(|| t::DANGER.iter().map(|w| Key::new(w)).collect());
        let mut toks = strip_wrapping(said).to_vec();
        static HALT: LazyLock<[Key; 2]> = LazyLock::new(|| ["ruko", "roko"].map(Key::new));
        if (1..=2).contains(&toks.len()) && toks.iter().all(|w| { let k = Key::new(&w.norm); HALT.iter().any(|h| k.blurs_with(h, 0.75)) }) {
            return found(Resolution::Control { control: Control::Stop }, false);
        }
        // "Volume Kamkaro", "Chromekolo"
        if let Some((front, verb)) = toks.last().and_then(|w| ["karo", "caro", "kholo", "kolo", "colo"].iter().find_map(|v| Some((w.norm.strip_suffix(v)?.to_owned(), *v)))).filter(|s| s.0.len() > 2) {
            toks.pop();
            toks.extend([Tok::new(&front), Tok::new(verb)]);
        }
        // A lone short word ("mood") is more likely talk than a command.
        if toks.iter().filter(|w| !has(&["the", "a", "my", "it", "this", "that"], &w.norm)).map(|w| w.norm.len()).sum::<usize>() < 5 { return None; }
        // "posted it" tells of something; it is no "paste it".
        if doubtful(said) || toks[0].norm.len() > 4 && toks[0].norm.ends_with("ed") { return None; }
        for (from, to) in t::GARBLED { replace_all(&mut toks, from, to); }
        static HINDI_SOUNDS: LazyLock<Vec<Key>> = LazyLock::new(|| t::HINDI_SOUNDS.iter().map(|w| Key::new(w)).collect());
        // "Chrome Colo", not "chrome color".
        if toks.len() > 1 && let Some(last) = toks.last_mut().filter(|w| w.norm.ends_with('o') || w.norm.ends_with("ow")) {
            let key = Key::new(&last.norm);
            if let Some(k) = HINDI_SOUNDS.iter().find(|k| key.blurs_with(k, 0.4)) { last.norm = k.text.clone(); }
        }
        let known = |w: &str| w.len() < 3 || number(&[w]).is_some() || PHRASES.words.contains(w)
            || [t::VERBS, t::GLUE, t::VOL_UP, t::VOL_DOWN, t::SMALL, t::BIG, t::DANGER, t::DANGER_VERBS, t::QUESTION, t::NEGATION].iter().any(|l| has(l, w));
        if toks.len() > 8 || toks.iter().any(|w| has(t::DANGER, &w.norm) || has(t::NEGATION, &w.norm)) || toks.first().is_some_and(|w| has(t::QUESTION, &w.norm) || has(t::DANGER_VERBS, &w.norm)) { return None; }
        let (mut i, mut changed) = (0, words(&toks) != words(strip_wrapping(said)));
        while i < toks.len() {
            for n in [2, 1] {
                let Some(heard) = toks.get(i..i + n) else { continue };
                // "scream shot", but not "paws the".
                if known(&heard[n - 1].norm) { continue; }
                let key = Key::new(&join(heard));
                if RISKY.iter().any(|r| key.blurs_with(r, 0.4)) { return None; }
                let near = |k: &Key| key.similarity(k).max(if key.blurs_with(k, if n == 2 { 0.6 } else { 0.39 }) { 0.86 + 0.1 * key.similarity(k) } else { 0.0 });
                let Some((s, best)) = SOUNDS.iter().map(|k| (near(k), k)).max_by(|a, b| a.0.total_cmp(&b.0)) else { continue };
                if s >= if n == 2 { 0.85 } else { 0.76 } {
                    let src = toks[i].src;
                    toks.splice(i..i + n, [Tok { src, ..Tok::new(&best.text) }]);
                    changed = true;
                    break;
                }
            }
            i += 1;
        }
        if !changed { return None; }
        let Resolution::Act { actions, confidence, label, .. } = self.whole(toks, Cx { guessed: true, ..cx })?.res else { return None };
        if actions.iter().any(|a| matches!(a, Action::Window { op: WindowOp::Close, .. }) || *a == key_action("ctrl+w")) {
            // Losing work over a word we guessed is not worth it.
            return match actions.as_slice() {
                [Action::Window { hwnd: Some(h), .. }] => cx.ctx.windows.iter().find(|w| w.hwnd == *h).and_then(|w| ask("Close this one?", vec![format!("Close {}", w.title)])),
                [Action::Hotkey { .. }] => ask("Close this tab?", vec!["Close this tab".into()]),
                _ => None,
            };
        }
        if actions.iter().any(|a| matches!(a, Action::TypeText { .. })) { return None; }
        act(actions, confidence * 0.85, label, false)
    }

    /// Open windows matching a spoken name: (score, matched by app rather than title, window), best first, front first on ties.
    fn windows<'a>(&self, target: &str, ctx: &'a DesktopContext) -> Vec<(f32, bool, &'a WindowInfo)> {
        let key = Key::new(target);
        let ws: Vec<&str> = target.split(' ').collect();
        let mut out: Vec<(f32, bool, &WindowInfo)> = ctx.windows.iter().filter_map(|w| {
            let nick = t::EXES.iter().find(|e| e.0 == w.app).map_or("", |e| e.1);
            let app = std::iter::once(w.app.as_str()).chain(nick.split('|')).filter(|n| !n.is_empty()).map(|n| key.similarity_to(n)).fold(0.0, f32::max);
            let lower = w.title.to_lowercase().replace(['\'', '\u{2019}'], "");
            let has_all = ws.iter().all(|x| x.len() > 1 && (devanagari(&lower) || lower.contains(x))) && {
                let title = norm(&w.title);
                ws.iter().all(|x| title.split([' ', '.']).any(|y| y == *x))
            };
            let by_title = w.title.split(" - ").chain([w.title.as_str()])
                .map(|s| key.similarity_to(s)).fold(if has_all { 0.88 } else { 0.0 }, f32::max);
            let best = app.max(by_title);
            (best >= ASK).then_some((best, app >= by_title, w))
        }).collect();
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        out
    }

    fn alias(&self, name: &str) -> Option<&str> { self.names.iter().find_map(|n| match &n.goal { Goal::Say(v) if n.key.text == name => Some(v.as_str()), _ => None }) }
    /// Resolves "my editor" style names before looking at windows.
    fn unalias(&self, target: &[Tok]) -> String {
        let text = join(target);
        self.alias(&text).map(norm).unwrap_or_else(|| join(after(target, &["the", "my"]).unwrap_or(target)))
    }

    fn known_app(&self, target: &str) -> bool { self.lookup(&self.app_names, target).first().is_some_and(|h| h.0 >= ACT_CLOSE) }

    fn focus(&self, target: &[Tok], titles_too: bool, cx: Cx) -> Option<Found> {
        let mut target = after(target, &["back to", "over to", "to", "on"]).unwrap_or(target);
        while let Some(at) = ["window", "app", "tab", "document", "file", "spreadsheet"].iter().find_map(|p| ends(target, p)) { if at == 0 { break; } target = &target[..at]; }
        let name = self.unalias(target);
        if name.is_empty() { return found(Resolution::Nothing, false); }
        if matches!(name.as_str(), "it" | "this" | "that" | "them") { return None; }
        let hits = self.windows(&name, cx.ctx);
        if let Some(&(s, by_app, w)) = hits.first() && s >= ACT && (titles_too || by_app) {
            return act(vec![Action::FocusWindow { hwnd: w.hwnd, title: w.title.clone() }], s, format!("Switch to {}", w.title), by_app && s >= 0.98 && !self.longer_name_exists(&name, &Goal::Say(String::new())));
        }
        self.open(target, ACT, cx)
    }

    fn window_op(&self, op: WindowOp, target: &[Tok], cx: Cx) -> Option<Found> {
        let mut target = target;
        let tab = ends(target, "tab").is_some() || ends(target, "tabs").is_some();
        while let Some(at) = ["window", "app", "application", "program"].iter().find_map(|p| ends(target, p)) { target = &target[..at]; }
        let name = self.unalias(target);
        if name.is_empty() || matches!(name.as_str(), "this" | "it" | "that" | "current") {
            let w = cx.ctx.foreground()?;
            if name.is_empty() && op == WindowOp::Close { return ask("Close what?", vec![format!("Close {}", w.title)]); }
            return act(vec![Action::Window { op, hwnd: Some(w.hwnd) }], 0.97, format!("{} this window", window_verb(op)), false);
        }
        if tab || target.len() > 6 { return None; }
        let hits = self.windows(&name, cx.ctx);
        let closed = self.known_app(&name);
        let Some(&(s, by_app, w)) = hits.first() else { return found(escalate(cx.said), closed) };
        if op == WindowOp::Close {
            let same: Vec<_> = hits.iter().filter(|h| h.0 > s - MARGIN).collect();
            let exact_title = name == norm(&w.title);
            if !exact_title && (same.len() > 1 || s < ACT_CLOSE || !by_app) {
                let mut titles: Vec<String> = same.iter().map(|h| format!("Close {}", h.2.title)).collect();
                titles.dedup();
                titles.truncate(5);
                return ask(if titles.len() > 1 { "Close which one?" } else { "Close this one?" }, titles);
            }
        } else if s < ACT { return ask("Which window?", vec![format!("{} {}", window_verb(op), w.title)]); }
        act(vec![Action::Window { op, hwnd: Some(w.hwnd) }], s, format!("{} {}", window_verb(op), w.title), closed)
    }

    /// Returns `Some` for anything that is a search, including ones that must go to Claude.
    fn search(&self, toks: &[Tok], cx: Cx) -> Option<Found> {
        const VERBS: &[&str] = &["google karo", "search the web for", "search the internet for", "search online for", "search web for", "do a google search for", "do a search for", "google search for", "google search", "google for", "google",
            "search for", "search up", "search", "look up", "look for"];
        if let Some(rest) = after(toks, &["show me", "pull up", "bring up"]) {
            let at = rest.iter().rposition(|w| w.norm == "on").filter(|at| *at > 0)?;
            let place = join(&rest[at + 1..]);
            if rest[0].norm == "how" || page_of_a_site(toks).is_some() { return None; }
            if rest[..at].iter().any(|w| has(t::POINTING, &w.norm)) || searchable(&place).is_none() { return None; }
            return self.search(&[&[Tok::new("find")], rest].concat(), cx);
        }
        // "youtube search lofi beats"
        if let Some(at) = toks.iter().take(3).position(|w| w.norm == "search").filter(|at| *at > 0) && let name = join(&toks[..at]) && searchable(&name).is_some() {
            let q = after(&toks[at + 1..], &["for"]).unwrap_or(&toks[at + 1..]);
            let turned: Vec<Tok> = std::iter::once(toks[at].clone()).chain(toks[..at].iter().cloned()).chain([Tok::new("for")]).chain(q.iter().cloned()).collect();
            return if q.is_empty() { found(Resolution::Nothing, false) } else { self.search(&turned, cx) };
        }
        let play = toks[0].norm == "play" || toks[0].norm == "find" || toks[0].norm == "watch";
        let q = if play { &toks[1..] } else { after(toks, VERBS)? };
        let play_only = play && toks[0].norm != "find";
        let google = toks[0].norm == "google";
        // Google Pay, Google Maps and so on are names.
        if google && toks.get(1).is_some_and(|w| has(&["pay", "drive", "maps", "map", "docs", "doc", "sheets", "slides", "calendar", "chrome", "meet", "photos", "keep", "forms", "classroom"], &w.norm)) { return None; }
        if q.is_empty() { return if play { None } else { found(Resolution::Nothing, false) }; }
        let give_up = || found(escalate(cx.said), false);
        let verb = &toks[..toks.len() - q.len()];
        let (q, new_tab) = without(q, t::NEW_TAB_FIRST, t::NEW_TAB_LAST);
        let (q, here) = without(q, t::HERE_FIRST, t::HERE_LAST);
        if q.is_empty() { return give_up(); }
        // A second instruction after the query.
        if (1..q.len()).any(|i| matches!(q[i - 1].norm.as_str(), "and" | "then" | "phir") && (is_verb(&q[i..]) || has(&["sort", "filter", "summarize", "summarise", "pick", "explain", "click", "compare"], &q[i].norm) || starts(&q[i..], "read me").is_some())) { return give_up(); }
        // Only one thing of what is there, and which one the AI has to see.
        if play && q.iter().any(|w| has(&["first", "second", "third", "last", "latest", "next", "previous", "this", "that", "my"], &w.norm)) && q.iter().any(|w| w.norm == "on") && q.last().is_some_and(|w| w.norm != "page") { return give_up(); }
        if after(q, &["emails", "email", "messages", "my email", "my emails"]).is_some() { return give_up(); }

        let mut site: Option<(&'static str, &'static str)> = None;
        let mut query = q;
        // For the search field of the page in front, when that is asked about. Playing is not searching, and a new tab has another page.
        let page = cx.page.filter(|_| !play_only && !google && !new_tab);
        let here_on = |place: &str| page.is_some_and(|a| place.is_empty() || is_site(place, a));
        let mut in_field = false;
        let site_of = |w: &[Tok]| {
            let text = join(after(w, &["the"]).unwrap_or(w));
            let key = Key::new(&text);
            t::SITES.iter().filter(|s| !s.2.is_empty()).find(|s| s.0.split('|').any(|n| key.similarity(&Key::new(n)) >= 0.85)).map(|s| (s.0.split('|').next().unwrap_or(s.0), s.2))
        };
        // "google how to sell on amazon"
        let question = google && has(t::ASKING, &q[0].norm);
        if !question && let Some(at) = q.iter().rposition(|w| matches!(w.norm.as_str(), "on" | "in" | "at")) && at > 0 && at + 1 < q.len() {
            let place = &q[at + 1..];
            // "search skyjet in canva search", "search for shoes in the search bar"
            let field = ["search bar", "search box", "search field", "search"].iter().find_map(|f| ends(place, f)).filter(|_| !has(t::ASKING, &q[0].norm));
            let place = &place[..field.unwrap_or(place.len())];
            let p = join(after(place, &["my", "the", "this"]).unwrap_or(place));
            if let Some(s) = site_of(place) { site = Some(s); query = &q[..at]; }
            else if here_on(&p) { in_field = true; query = &q[..at]; }
            else if field.is_some() || known_site(&p) || page.is_some() && q[at].norm == "on" { return give_up(); }
            else if p == "downloads" || has(t::ON_DISK, &p) { return self.files(&q[..at], cx); }
            else if p == "page" && !play_only { return find_on_page(&q[..at], cx).or_else(give_up); }
            else if matches!(p.as_str(), "page" | "document" | "file" | "code" | "email" | "inbox" | "tab" | "window" | "contacts" | "calendar" | "notes") || self.known_app(&p) { return give_up(); }
        }
        if site.is_none() && !play && !google && let Some(at) = q.iter().position(|w| w.norm == "for") && at > 0 && at + 1 < q.len() {
            let place = join(after(&q[..at], &["my", "the"]).unwrap_or(&q[..at]));
            if let Some(s) = site_of(&q[..at]) { site = Some(s); query = &q[at + 1..]; }
            else if here_on(&place) { in_field = true; query = &q[at + 1..]; }
            else if known_site(&place) { return give_up(); }
            else if matches!(place.as_str(), "this page" | "page") { return find_on_page(&q[at + 1..], cx).or_else(give_up); }
            else if has(t::ON_DISK, &place) { return self.files(&q[at + 1..], cx); }
            else if matches!(place.as_str(), "email" | "emails" | "inbox" | "messages" | "calendar" | "document" | "sheet" | "spreadsheet" | "chat" | "folder" | "pdf" | "notes" | "contacts") || self.known_app(&place) { return give_up(); }
        }
        // Without a named place the search belongs to the site the user is on.
        let named_web = verb.iter().any(|w| has(t::ON_THE_WEB, &w.norm));
        if !play && site.is_none() && !in_field && q.iter().any(|w| matches!(w.norm.as_str(), "file" | "files")) && matches!(q[0].norm.as_str(), "my" | "file" | "the" | "a") {
            return self.files(q, cx);
        }
        if site.is_none() && !in_field && (here || !play && !named_web) {
            site = site_in_front(cx.ctx);
            // Only Claude can find the search field of a page we do not know. A window that is still to open has no title.
            if site.is_none() && (here && cx.ctx.foreground().is_some_and(|w| !w.title.is_empty()) || !new_tab && page_in_front(cx.ctx)) { if page.is_none() || q[0].norm == "on" { return give_up(); } in_field = true; }
        }
        if play && site.is_none() && !in_field { return if toks[0].norm == "find" { self.files(q, cx) } else { None }; }
        // "google this", "my liked songs": points at something only Claude can look up.
        if matches!(query.first().map(|w| w.norm.as_str()), None | Some("pe" | "par" | "this" | "that" | "it" | "my" | "these" | "him" | "her" | "them")) { return give_up(); }
        // "find the article about the taj mahal": a search finds the topic, not the wish.
        if let Some(topic) = after(query, &["the article about", "an article about", "article about", "the article on", "an article on", "the page about", "a page about", "the page on"]).filter(|t| !t.is_empty()) { query = topic; }
        let (name, prefix) = site.unwrap_or(("the web", t::WEB_SEARCH));
        let query = join_raw(query);
        if in_field { return act(vec![Action::TypeText { text: query }], 0.96, IN_FIELD, false); }
        let mut actions = vec![Action::OpenUrl { url: format!("{}{}", self.at_home(prefix), encode(&query)) }];
        // A search stays in the tab of its site, so a new tab has to be there first. Outside a browser every link gets one.
        // There the empty fragment keeps it out of a tab with other results.
        if new_tab && browser_in_front(cx.ctx) { actions.insert(0, key_action("ctrl+t")); } else if new_tab && let [Action::OpenUrl { url }] = actions.as_mut_slice() && !url.contains('#') { url.push('#'); }
        act(actions, 0.96, format!("Search {name} for {query}"), false)
    }

    /// `q` is what to look for. Only names are searchable, so descriptions go to Claude.
    fn files(&self, q: &[Tok], cx: Cx) -> Option<Found> {
        let named = q.iter().any(|w| matches!(w.norm.as_str(), "file" | "files" | "document" | "pdf" | "spreadsheet" | "called" | "named"));
        let vague = q.iter().any(|w| matches!(w.norm.as_str(), "i" | "we" | "yesterday" | "today" | "last" | "latest" | "recent" | "newest" | "oldest" | "from" | "that" | "which" | "about" | "all" | "every" | "and" | "with" | "largest" | "biggest" | "this" | "in" | "on"));
        let asked_for_files = cx.said.iter().any(|w| has(t::ON_DISK, &w.norm));
        // "a song called pause"
        let other = q.iter().any(|w| has(&["song", "songs", "video", "movie", "film", "album", "artist", "restaurant", "place", "game", "app", "website", "person", "book", "online"], &w.norm));
        if vague || other || !(named || asked_for_files) { return found(escalate(cx.said), false); }
        let query: Vec<Tok> = q.iter().filter(|w| !matches!(w.norm.as_str(), "file" | "files" | "called" | "named" | "my" | "the" | "a" | "document" | "for")).cloned().collect();
        if query.is_empty() || query.len() > 5 { return found(escalate(cx.said), false); }
        let query = join_raw(&query);
        act(vec![Action::SearchFiles { query: query.clone() }], 0.93, format!("Find files: {query}"), false)
    }

    /// `text` is the original sentence, so that dictation keeps its case and punctuation.
    fn dictate(toks: &[Tok], text: &str, cx: Cx) -> Option<Found> {
        let verb = toks.iter().take_while(|w| has(&["type", "dictate"], &w.norm)).count();
        if verb == 0 {
            // "write good morning" and "good morning likho", but "write a poem" is for the AI.
            let body = after(toks, &["write"]).or_else(|| ["likho", "likh do", "likh dijiye"].iter().find_map(|p| ends(toks, p)).map(|at| &toks[..at]))?;
            let body = ["please", "here", "yahan", "yaha"].iter().find_map(|p| ends(body, p)).map_or(body, |at| &body[..at]);
            return if has(t::SET_TEXT, &join(body)) { act(vec![Action::TypeText { text: join_raw(body) }], 0.95, "Type text", false) } else { None };
        }
        let mut body = &toks[verb..];
        // "type in the search box shoes", "type in cell B2 500"
        if starts(body, "in").is_some() && body.iter().skip(1).take(4).any(|w| has(&["box", "bar", "cell", "field", "chat"], &w.norm)) { return found(escalate(cx.said), false); }
        if toks[0].norm == "type" && let Some(rest) = after(body, &["out", "in"]) && !rest.is_empty() { body = rest; }
        let Some(first) = body.first() else { return found(Resolution::Nothing, false) };
        let give_up = || found(escalate(cx.said), false);
        // "type a reply to…" asks for writing, not for those words.
        let compose = body.iter().take(4).any(|w| has(&["email", "mail", "message", "reply", "letter", "summary", "paragraph", "essay", "password", "poem", "note", "response", "report", "list", "answer",
            "address", "story", "comment", "otp", "pin", "number", "name", "signature", "caption", "tweet", "apology", "post", "bio"], &w.norm)) && has(&["a", "an", "my", "the", "up", "his", "her", "their", "some"], &first.norm)
            || (1..body.len()).any(|i| body[i].norm == "points" && body[i - 1].norm == "bullet") || matches!(words(body)[..], ["it", "again"] | ["todays" | "today's" | "today", "date"] | ["the", "date"]);
        // "type hello, press enter"
        let spoken: Vec<&str> = text.split_whitespace().collect();
        let pressed = spoken.windows(2).any(|p| p[0].ends_with([',', '.', ';', '!']) && has(&["press", "send", "hit", "click", "enter"], &norm(p[1])));
        let second = (1..body.len()).any(|i| matches!(body[i - 1].norm.as_str(), "and" | "then") && is_verb(&body[i..]));
        // "type Name in the first cell", "type My Holiday as the title": the end says where, and is not to be typed.
        let placed = (1..body.len()).any(|i| has(&["in", "into", "as", "on", "at", "under"], &body[i].norm)
            && body[i + 1..].iter().take(4).any(|w| has(&["cell", "cells", "column", "row", "title", "heading", "header", "subtitle", "field", "box", "subject", "slide", "note", "bar", "chat", "channel", "group", "form", "document", "window"], &w.norm)))
            || body.len() > 2 && has(&["in", "into", "on"], &body[body.len() - 2].norm) && has(&["notepad", "word", "excel", "chrome", "whatsapp", "slack", "discord", "telegram", "teams", "gmail", "notion"], &body[body.len() - 1].norm);
        if compose || second || placed || pressed || matches!(first.norm.as_str(), "this" | "what") && body.len() < 3 { return give_up(); }
        let at = body[0].src;
        let mut words: Vec<&str> = text.split_whitespace().skip(at).filter(|w| !has(t::FILLERS, &norm(w))).collect();
        // "type 500 here", but "type I am here".
        if let [.., before, last] = words[..] && has(&["here", "yahan", "yaha"], &norm(last)) && !has(&["am", "is", "are", "was", "were", "be", "come", "right", "not", "from", "in", "over", "out", "up", "stay", "live", "wait"], &norm(before)) { words.pop(); }
        let typed = words.join(" ");
        if typed.is_empty() || typed.chars().any(char::is_control) { return give_up(); }
        act(vec![Action::TypeText { text: typed }], 0.95, "Type text", false)
    }

    fn workflow(&self, toks: &[Tok]) -> Option<Found> {
        let verb = after(toks, &["run", "start", "do", "begin", "launch", "execute", "play"]);
        let mut target = verb.unwrap_or(toks);
        while let Some(rest) = after(target, &["my", "the"]) { target = rest; }
        if let Some(at) = ends(target, "workflow").filter(|at| *at > 0) { target = &target[..at]; }
        if target.is_empty() { return None; }
        let key = Key::new(&join(target));
        let (s, name) = self.workflows.iter().map(|(k, n)| (key.similarity(k), n)).max_by(|a, b| a.0.total_cmp(&b.0))?;
        (s >= if verb.is_some() { 0.8 } else { 1.0 }).then(|| Found { res: Resolution::RunWorkflow { name: name.clone() }, closed: true })
    }

    /// "Close <exact title>" and "Open <exact name>", as offered in our own questions, whatever words the name contains.
    fn exact_offer(&self, text: &str, cx: Cx) -> Option<Found> {
        let (verb, rest) = text.trim().split_once(' ')?;
        let rest = rest.trim();
        let window = || cx.ctx.windows.iter().find(|w| w.title.eq_ignore_ascii_case(rest));
        match verb.to_lowercase().as_str() {
            v @ ("close" | "minimize" | "maximize" | "restore") => {
                let op = match v { "close" => WindowOp::Close, "minimize" => WindowOp::Minimize, "maximize" => WindowOp::Maximize, _ => WindowOp::Restore };
                window().and_then(|w| act(vec![Action::Window { op, hwnd: Some(w.hwnd) }], 1.0, format!("{} {}", window_verb(op), w.title), false))
            }
            "open" => {
                let (i, a) = self.apps.iter().enumerate().find(|(_, a)| a.name.eq_ignore_ascii_case(rest))?;
                act(vec![Action::LaunchApp { app_id: a.id.clone(), name: a.name.clone() }], 1.0, format!("Open {}", a.name), !self.longer_name_exists(&norm(rest), &Goal::App(i)))
            }
            _ => None,
        }
    }

    /// Splits compounds. Half a request is never run: either every part is a simple command or Claude gets it all.
    fn whole(&self, toks: Vec<Tok>, cx: Cx) -> Option<Found> {
        if let Some(f) = steer(&toks, cx.recent) { return Some(f); }
        let toks = strip_wrapping(&toks).to_vec();
        if doubtful(&toks) { return None; }
        if toks.is_empty() { return found(Resolution::Nothing, false); }
        // An editor has a terminal and lines of its own, and a folder opens a terminal in its place.
        let front = cx.ctx.foreground().map_or("", |w| w.app.as_str());
        let editor = has(t::EDITORS, front) || has(&["devenv", "idea64", "pycharm64"], front);
        let said: Vec<&str> = toks.iter().map(|w| w.norm.as_str()).filter(|w| !has(&["the", "a"], w)).collect();
        if editor && (matches!(said.as_slice(), [.., "terminal"] | [.., "terminal", "here"]) || matches!(said.as_slice(), ["go", "to", "line", ..])) || front == "explorer" && said.ends_with(&["terminal", "here"]) {
            return found(escalate(cx.said), false);
        }
        if let Some(f) = self.workflow(&toks) { return Some(f); }
        if cx.depth == 0 && let Some(v) = self.alias(&join(&toks)) {
            let v = tokenize(v);
            return self.whole(v.clone(), cx.deeper()).filter(|f| !matches!(f.res, Resolution::Escalate { .. })).or_else(|| self.open(&v, ACT, cx.deeper()));
        }
        let phrase = canon(&words(&toks));
        if let Some(d) = PHRASES.exact.get(&phrase) { return perform(*d, 1.0, PHRASES.closed(&phrase, *d), cx.ctx, cx.recent); }
        let verb_last = toks.last().is_some_and(|w| has(&["chalao", "dhoondo", "jao", "kholo", "karo"], &w.norm));
        if !verb_last && let Some(f) = self.search(&toks, cx) { return Some(f); }
        let joins = |w: &Tok| matches!(w.norm.as_str(), "and" | "then" | "aur" | "phir");
        if toks.last().is_some_and(joins) { return found(Resolution::Nothing, false); }
        let parts: Vec<Vec<Tok>> = toks.split(joins).map(|p| hinglish(strip_wrapping(p))).filter(|p| !p.is_empty()).collect();
        if parts.is_empty() { return found(Resolution::Nothing, false); }
        if let [one] = parts.as_slice() { return self.search(one, cx).or_else(|| self.clause(one, cx)); }
        let mut all = Vec::new();
        let (mut labels, mut sure) = (Vec::new(), 1f32);
        let slot = t::SLOTS.iter().find(|v| parts[0][0].norm == **v);
        // What the previous step put in front is not there yet when keys would be pressed.
        let mut unsettled = false;
        let mut complete = true;
        for (i, p) in parts.iter().enumerate() {
            let bare = i > 0 && !is_verb(p) && !PHRASES.exact.contains_key(&canon(&words(p)));
            let inherited: Vec<Tok> = match slot { Some(v) if bare => std::iter::once(Tok::new(v)).chain(p.iter().cloned()).collect(), _ => p.clone() };
            let Some(Found { res: Resolution::Act { actions, confidence, label, .. }, closed }) = self.search(&inherited, cx).or_else(|| self.clause(&inherited, cx)) else { return None };
            let on_front = actions.iter().any(|a| matches!(a, Action::Hotkey { .. } | Action::Scroll { .. } | Action::TypeText { .. }))
                || matches!(actions.as_slice(), [Action::Window { hwnd, .. }] if *hwnd == cx.ctx.foreground().map(|w| w.hwnd) && PHRASES.exact.contains_key(&canon(&words(&inherited))));
            if on_front && unsettled { return None; }
            unsettled |= actions.iter().any(|a| matches!(a, Action::LaunchApp { .. } | Action::OpenUrl { .. } | Action::OpenPath { .. } | Action::PreviousWindow));
            all.extend(actions);
            complete &= closed;
            labels.push(label);
            sure = sure.min(confidence);
        }
        act(all, sure, labels.join(", then "), complete)
    }

    /// One simple command. `None` means Claude.
    fn clause(&self, toks: &[Tok], cx: Cx) -> Option<Found> {
        let ws = words(toks);
        let phrase = canon(&ws);
        if let Some(d) = PHRASES.exact.get(&phrase) { return perform(*d, 1.0, PHRASES.closed(&phrase, *d), cx.ctx, cx.recent); }
        let first = *ws.first()?;

        // A name may contain a risky word ("Google Pay"), so a near-exact name is looked up before the guards.
        let opened = after(toks, &["open", "launch"]).map(|rest| self.open(rest, ACT, cx));
        if let Some(Some(f)) = &opened && (matches!(f.res, Resolution::Act { confidence, .. } if confidence >= 0.85) || f.res == Resolution::Nothing) { return opened?; }
        if first == "press" { return press(&ws); }
        if has(&["ctrl", "control"], first) && let Some(f) = press(&ws) { return Some(f); }
        if let Some(f) = page_of_a_site(toks) { return Some(f); }
        if ws.iter().any(|w| has(t::DANGER, w) || has(t::NEGATION, w) || has(t::ANYWHERE_QUESTION, w)) || has(t::DANGER_VERBS, first) && !matches!(first, "move") || has(t::QUESTION, first) { return None; }

        if let Some(f) = brightness_grammar(&ws).or_else(|| volume_grammar(&ws)).or_else(|| scroll_grammar(&ws, cx.ctx)) { return Some(f); }

        // Browsers map ctrl+9 to the last tab, not the ninth.
        if let Some(at) = ws.iter().position(|w| *w == "tab") && (matches!(first, "go" | "switch" | "open" | "tab" | "show" | "jump") || at == 1 && ws.len() == 2) {
            let rest: Vec<&str> = ws[at + 1..].iter().copied().filter(|w| *w != "number").collect();
            let ordinal = ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth"].iter().position(|o| at > 0 && ws[at - 1] == *o).map(|i| i as u32 + 1);
            let n = match rest.as_slice() { [] => ordinal, ["to" | "too"] => Some(2), ["for"] => Some(4), r => number(r).filter(|(_, used)| *used == r.len()).map(|n| n.0) };
            let plain = ws[..at].iter().all(|w| has(&["go", "to", "switch", "the", "open", "show", "me", "jump", "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth"], w));
            return match n { Some(n @ 1..=8) if plain => act(vec![key_action(&format!("ctrl+{n}"))], 0.95, format!("Go to tab {n}"), false), _ => None };
        }

        if let Some(f) = convert(&ws) { return Some(f); }

        // "snap X left", "move this to the right side"
        if let Some(rest) = after(toks, &["snap", "move", "put", "dock", "tile"]) {
            let mut r = rest;
            while let Some(at) = ["side", "half", "of the screen", "side of the screen"].iter().find_map(|p| ends(r, p)) { r = &r[..at]; }
            let op = match r.last()?.norm.as_str() { "left" => WindowOp::SnapLeft, "right" => WindowOp::SnapRight, _ => return None };
            r = &r[..r.len() - 1];
            while let Some(at) = ["to the", "on the", "to", "on", "the"].iter().find_map(|p| ends(r, p)) { r = &r[..at]; }
            return match self.window_op(op, r, cx) { Some(Found { res: Resolution::Act { actions, confidence, label, .. }, .. }) if confidence >= ACT => act(actions, confidence, label, false), _ => None };
        }
        for (verbs, op) in [
            (&["minimize", "hide"][..], WindowOp::Minimize), (&["maximize", "full screen"][..], WindowOp::Maximize), (&["restore"][..], WindowOp::Restore),
            (&["close", "quit", "exit", "shut down", "close down"][..], WindowOp::Close),
        ] {
            if let Some(rest) = after(toks, verbs) { return self.window_op(op, rest, cx); }
        }
        if let Some(rest) = after(toks, &["switch back to", "switch over to", "switch to", "switch", "focus on", "focus", "bring up", "bring", "jump to", "change to", "show me", "show"]) {
            let rest = ["to the front", "to front", "up", "forward"].iter().find_map(|p| ends(rest, p)).map_or(rest, |at| &rest[..at]);
            return self.focus(rest, first != "show", cx);
        }
        if let Some(rest) = after(toks, &["get", "move"]) && let Some(at) = ["out of the way", "out of my way"].iter().find_map(|p| ends(rest, p)) { return self.window_op(WindowOp::Minimize, &rest[..at], cx); }
        if let Some(rest) = after(toks, &["get", "id like", "i want", "i need"]) && let Some(at) = ["open", "going", "running", "up"].iter().find_map(|p| ends(rest, p)) { return self.want(&rest[..at], cx); }
        if let Some(rest) = after(toks, &["go back to", "go to", "goto", "take me to", "get me to", "bring me to", "head to", "head over to", "go over to", "go into", "navigate to"]) { return self.focus(rest, false, cx); }
        if let Some(rest) = after(toks, &["i need", "i want", "give me", "get me", "let me have", "let me use", "use"]) { return self.want(rest, cx).or_else(|| volume_grammar(&words(rest))); }
        if let Some(f) = opened { return f; }
        if let Some(rest) = after(toks, &["fire up", "pull up", "load up", "load", "pop open"]) { return self.open(rest, ACT, cx); }
        if let Some(rest) = after(toks, &["run", "start up", "start", "visit", "opening", "browse", "check out", "check"]) { return self.open(rest, 0.85, cx); }

        // One guess is enough: repaired words must fit a phrase exactly.
        if !cx.guessed && ws.len() <= 9 && let Some((d, s)) = PHRASES.nearest(&phrase) && !matches!(d, Do::Ctl(_) | Do::Again | Do::Noise) {
            // Nor is a tab, or what was cut or pasted over.
            if matches!(d, Do::Key("ctrl+w" | "ctrl+x" | "ctrl+v")) { return None; }
            // Losing a window over a loose match is not worth it.
            if d == Do::Win(WindowOp::Close) { let w = cx.ctx.foreground()?; return ask("Close this window?", vec![format!("Close {}", w.title)]); }
            return perform(d, s, false, cx.ctx, cx.recent);
        }
        // "opin gmail"
        if ws.len() > 1 && !has(t::VERBS, first) {
            let k = Key::new(first);
            if let Some(v) = ["open", "launch", "switch", "minimize", "maximize", "scroll"].iter().find(|v| { let v = Key::new(v); k.compact.len() > 3 && k.similarity(&v) >= ACT && k.same_sound(&v) }) {
                let mut fixed = toks.to_vec();
                fixed[0] = Tok::new(v);
                return self.clause(&fixed, cx);
            }
        }
        // A bare name, e.g. the answer to "Which one?". "Medium" may be a size.
        if ws == ["medium"] || ws == ["code"] { return None; }
        self.open(toks, 0.98, cx).filter(|f| matches!(f.res, Resolution::Act { .. })).map(|f| Found { closed: false, ..f })
    }

    fn prepare(&self, text: &str) -> Vec<Tok> {
        let mut toks = tokenize(text);
        // "25 mm"
        let size: Vec<usize> = toks.windows(2).filter(|p| p[1].norm == "mm" && p[0].norm.starts_with(|c: char| c.is_ascii_digit())).map(|p| p[1].src).collect();
        toks.retain(|w| !has(t::FILLERS, &w.norm) || size.contains(&w.src));
        toks
    }

    /// English words and names written in Devanagari: "vindo", "kailkuletar". Hindi words are left alone.
    fn loanwords(&self, toks: &mut Vec<Tok>) {
        static ENGLISH: LazyLock<Vec<Key>> = LazyLock::new(|| t::SPOKEN_ENGLISH.iter().map(|w| Key::new(w)).collect());
        static HINDI: LazyLock<HashSet<&str>> = LazyLock::new(|| t::SPELLINGS.iter().copied().chain(t::HINDI.iter().map(|h| h.0)).chain(t::STEMS.iter().flat_map(|s| [s.0, s.1]))
            .chain([t::REQUEST, t::NEGATION, t::DANGER, t::ANYWHERE_QUESTION, t::LEAD, t::TAIL, t::CORRECTIONS].concat())
            .chain(t::PHRASES.iter().flat_map(|p| p.0.split(['|', ' ']))).chain(["band", "pe", "par", "me", "mein", "aur", "phir", "yeh", "isko", "ise", "sab", "saare", "hai", "tha", "thi"])
            // "नोट" is a note.
            .filter(|w| *w != "not").collect());
        let mut i = 0;
        while i < toks.len() {
            for n in (1..=3).rev() {
                let Some(heard) = toks.get(i..i + n).filter(|h| h.iter().all(|w| devanagari(&w.raw) && !HINDI.contains(w.norm.as_str()) && number(&[&w.norm]).is_none())) else { continue };
                let text = join(heard);
                let to = t::LOANS.iter().find(|l| l.0 == text).map(|l| l.1.to_owned()).or_else(|| {
                    // One consonant is no evidence.
                    let key = Key::new(&text);
                    if key.compact.len() < 4 { return None; }
                    ENGLISH.iter().filter(|_| n < 3).chain(self.app_names.iter().chain(&self.names).filter(|x| x.weight != PREFIX && x.goal != Goal::Folder("home")).map(|x| &x.key))
                        .filter(|k| key.blurs_with(k, 0.3)).max_by(|a, b| key.similarity(a).total_cmp(&key.similarity(b))).map(|k| k.text.clone())
                });
                let Some(to) = to else { continue };
                let (src, raw) = (toks[i].src, join_raw(heard));
                let new: Vec<Tok> = to.split(' ').enumerate().map(|(k, w)| Tok { norm: w.into(), raw: if k == 0 { raw.clone() } else { String::new() }, src }).collect();
                i += new.len() - 1;
                toks.splice(i + 1 - new.len()..i + 1 - new.len() + n, new);
                break;
            }
            i += 1;
        }
    }

    /// Memory corrections and vocabulary: "flip pee dashboard" -> "Flipi dashboard".
    fn repair(&self, toks: &mut Vec<Tok>) {
        for (from, to) in &self.corrections { replace_all(toks, from, to); }
        spell(toks);
        if toks.iter().any(|w| devanagari(&w.raw)) { self.loanwords(toks); }
        for (from, to) in t::REWRITES { replace_all(toks, from, to); }
        if self.vocabulary.is_empty() { return; }
        let mut i = 0;
        while i < toks.len() {
            for n in (1..=3).rev().filter(|n| i + n <= toks.len()) {
                let heard = Key::new(&join(&toks[i..i + n]));
                if PHRASES.words.contains(&heard.text) { continue; }
                if let Some((_, word)) = self.vocabulary.iter().find(|(k, _)| heard.compact != k.compact && heard.same_sound(k) && heard.similarity(k) >= ASK) {
                    let src = toks[i].src;
                    toks.splice(i..i + n, [Tok { src, ..Tok::new(word) }]);
                    break;
                }
            }
            i += 1;
        }
    }

    /// What to type into the search field of the page in front, at this address, if the words ask for nothing but a search there.
    pub fn page_search(&self, text: &str, ctx: &DesktopContext, address: &str) -> Option<String> {
        match self.resolve_on(text, ctx, &Recent::default(), Some(address)).res {
            Resolution::Act { actions, label, .. } if label == IN_FIELD => actions.into_iter().find_map(|a| match a { Action::TypeText { text } => Some(text), _ => None }),
            _ => None,
        }
    }

    fn resolve_text(&self, text: &str, ctx: &DesktopContext, recent: &Recent) -> Found { self.resolve_on(text, ctx, recent, None) }
    fn resolve_on(&self, text: &str, ctx: &DesktopContext, recent: &Recent, page: Option<&str>) -> Found {
        let text = &decapitalize(text);
        let nothing = || Found { res: Resolution::Nothing, closed: false };
        let mut toks = self.prepare(text);
        if toks.is_empty() { return nothing(); }
        let base = Cx { ctx, recent, said: &[], depth: 0, guessed: false, page };
        if let Some(f) = self.exact_offer(text, base).or_else(|| folder_at(text)) { return f; }
        let body = strip_wrapping(&toks);
        // Before any repair: dictated words are the user's, stutters included. TAIL words are part of the text.
        let head = body.first().map_or(0, |b| toks.iter().position(|w| w.src == b.src).unwrap_or(0));
        if let Some(f) = Self::dictate(&toks[head..], text, Cx { said: &toks, ..base }) { return f; }

        // "search for cats, click the first one"
        let spoken: Vec<&str> = text.split_whitespace().collect();
        if body.first().is_some_and(|w| has(t::LOOKING, &w.norm))
            && spoken.windows(2).any(|p| p[0].ends_with([',', '.', ';']) && has(&["click", "open", "press", "sort", "filter", "compare", "summarize", "summarise", "read", "tell", "pick", "select", "play"], &norm(p[1]))) {
            return Found { res: escalate(&toks), closed: false };
        }

        self.repair(&mut toks);
        drop_repeats(&mut toks);
        let phrase = canon(&words(&toks));
        if let Some(d) = PHRASES.exact.get(&phrase) && let Some(f) = perform(*d, 1.0, PHRASES.closed(&phrase, *d), ctx, recent) { return f; }
        match self_correct(&toks) {
            Repair::Same => {}
            Repair::To(new) => toks = new,
            Repair::Nothing => return nothing(),
            Repair::Unclear => return Found { res: escalate(&toks), closed: false },
        }
        let said = toks.clone();
        let cx = Cx { said: &said, ..base };
        let plain = self.whole(toks, cx).unwrap_or_else(|| Found { res: escalate(&said), closed: false });
        if !matches!(plain.res, Resolution::Escalate { .. }) { return plain; }
        self.misheard(&said, cx).unwrap_or(plain)
    }

    pub fn resolve(&self, input: &Input) -> Resolution {
        let Found { mut res, closed } = self.resolve_text(input.text, input.ctx, input.recent);
        if input.partial {
            return match res {
                Resolution::Act { actions, confidence, label, .. } => {
                    let early = closed && actions.len() == 1 && actions.iter().all(|a| matches!(a, Action::OpenUrl { .. } | Action::LaunchApp { .. } | Action::FocusWindow { .. } | Action::PreviousWindow | Action::Media { .. }));
                    Resolution::Act { actions, confidence, label, early }
                }
                stop @ Resolution::Control { control: Control::Stop } => stop,
                _ => Resolution::Nothing,
            };
        }
        if matches!(res, Resolution::Escalate { .. }) && let Some(better) = self.second_guess(input) { res = better; }

        let heard = input.asr_confidence.clamp(0.0, 1.0);
        if heard < 0.5 {
            match &res {
                Resolution::Control { control: Control::Approve } => return Resolution::Clarify { question: "Did you say yes?".into(), options: vec!["Yes".into(), "No".into()] },
                Resolution::Act { actions, label, .. } if matches!(actions.as_slice(), [Action::Window { op: WindowOp::Close, .. }]) =>
                    return Resolution::Clarify { question: format!("{label}?"), options: actions.iter().filter_map(|a| match a {
                        Action::Window { hwnd: Some(h), .. } => input.ctx.windows.iter().find(|w| w.hwnd == *h).map(|w| format!("Close {}", w.title)),
                        _ => None,
                    }).collect() },
                _ => {}
            }
        }
        if let Resolution::Act { confidence, .. } = &mut res { *confidence *= 0.7 + 0.3 * heard; }
        res
    }

    /// A short phrase that made no sense may have been heard right in the recogniser's other guesses.
    fn second_guess(&self, input: &Input) -> Option<Resolution> {
        let risky = |text: &str| {
            let mut toks = self.prepare(text);
            self.repair(&mut toks);
            // A Hindi reading that is not a request ("usne chrome khola") outranks the English-only recogniser's guess.
            let story = devanagari(text) && !toks.last().is_some_and(|w| has(&["kholo", "karo", "chalao", "roko", "badhao", "jao", "lo", "dhoondo"], &w.norm));
            story || toks.len() > 6 || toks.iter().any(|w| has(t::ANYWHERE_QUESTION, &w.norm)) || toks.iter().any(|w| has(t::DANGER, &w.norm) || has(t::NEGATION, &w.norm) || has(t::DANGER_VERBS, &w.norm))
                || toks.first().is_some_and(|w| has(t::QUESTION, &w.norm))
        };
        if risky(input.text) || input.alternatives.iter().any(|a| risky(a)) { return None; }
        let mut only: Option<Resolution> = None;
        for alt in input.alternatives {
            let Resolution::Act { actions, confidence, label, .. } = self.resolve_text(alt, input.ctx, input.recent).res else { continue };
            if actions.iter().any(|a| matches!(a, Action::Window { op: WindowOp::Close, .. } | Action::TypeText { .. })) { return None; }
            match &only {
                Some(Resolution::Act { actions: a, .. }) if *a != actions => return None,
                Some(_) => {}
                None => only = Some(Resolution::Act { actions, confidence: confidence * 0.85, label, early: false }),
            }
        }
        only
    }

    /// False while the phrase could still go on, so the voice engine waits a little longer.
    pub fn is_complete(&self, text: &str) -> bool {
        // A stand-in window, so that "scroll down" and "close this window" resolve.
        let ctx = DesktopContext { windows: vec![WindowInfo { foreground: true, ..Default::default() }] };
        self.resolve_text(text, &ctx, &Recent::default()).closed
    }
}

#[derive(Clone, Copy)]
struct Cx<'a> { ctx: &'a DesktopContext, recent: &'a Recent, /** The corrected sentence, for escalation. */ said: &'a [Tok], depth: u8, /** Some words were replaced by what they sound like. */ guessed: bool, /** Address of the page in front, for `page_search`. */ page: Option<&'a str> }
impl Cx<'_> { fn deeper(self) -> Self { Self { depth: self.depth + 1, ..self } } }
