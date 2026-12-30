//! Several commands in one sentence, understood while it is still being spoken.
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub actions: Vec<Action>,
    pub label: String,
    /// Safe and trivially reversible, so it may run before the sentence ends.
    pub early: bool,
    /// Later words can add to this command but no longer change it.
    pub settled: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Understood commands from the start of the sentence, in order.
    pub commands: Vec<Command>,
    /// Everything from the first clause that was not understood.
    pub rest: Option<String>,
}

/// Stands for a window that the previous command opens and that does not exist yet.
const OPENED: i64 = i64::MIN;
/// A weaker match waits for the end of the sentence.
const ACT_EARLY: f32 = 0.8;

pub(super) const BROWSERS: &[&str] = &["chrome", "msedge", "edge", "firefox", "brave", "opera", "vivaldi"];
/// Keys that only change the view, or open something that is as easily closed.
const VIEW_KEYS: &[&str] = &["ctrl+t", "ctrl+shift+t", "ctrl+tab", "ctrl+shift+tab", "win+d", "win+tab", "ctrl+plus", "ctrl+minus", "ctrl+0", "f11", "ctrl+home", "ctrl+end", "ctrl+f"];

/// Where a search without a named site belongs.
#[derive(Clone, Copy, PartialEq)]
enum Place { Web, Site(&'static str, &'static str), /** Inside an app or page we cannot search. */ Inside }

/// What the commands so far leave in front of the user.
#[derive(Clone)]
struct Front { ctx: Option<DesktopContext>, place: Place, /** The front window is not known. */ lost: bool, /** Text may be typed there. */ typing: bool }

struct Clause { end: usize, next: usize, /** A connector or a new verb follows. */ joined: bool }

enum Heard { Run { actions: Vec<Action>, confidence: f32, label: String, guessed: bool }, Withdrawn, Stop, Unclear }

/// Length of the run of connectors at the start of `toks`, and whether it can hardly be part of a text ("then", not "and").
fn connector(toks: &[Tok]) -> Option<(usize, bool)> {
    let (mut n, mut strong) = (0, false);
    while let Some((p, len)) = t::JOINS.iter().find_map(|p| starts(&toks[n..], p).map(|len| (*p, len))) {
        // "phir se" is "again".
        if p == "phir" && toks.get(n + 1).is_some_and(|w| w.norm == "se") { break; }
        n += len;
        strong |= !matches!(p, "and" | "aur" | "and also");
    }
    (n > 0).then_some((n, strong))
}

/// Takes free text, in which "and" is usually just a word.
fn free(toks: &[Tok]) -> bool {
    let toks = strip_wrapping(toks);
    toks.first().is_some_and(|w| has(&["type", "dictate", "google", "search"], &w.norm)) || after(toks, &["look up", "look for", "do a google search"]).is_some()
        || toks.first().is_some_and(|w| has(&["play", "watch", "find"], &w.norm)) && {
            let to = (1..toks.len()).find(|i| connector(&toks[*i..]).is_some()).unwrap_or(toks.len());
            !PHRASES.exact.contains_key(&canon(&words(&toks[..to])))
        }
}
fn typing(toks: &[Tok]) -> bool { strip_wrapping(toks).first().is_some_and(|w| has(&["type", "dictate"], &w.norm)) }
fn hindi_verb(toks: &[Tok]) -> Option<&[Tok]> {
    match toks.last()?.norm.as_str() { "kholo" => Some(&toks[toks.len() - 1..]), "karo" if toks.len() > 1 => Some(&toks[toks.len() - 2..]), _ => None }
}
fn retraction(toks: &[Tok]) -> Option<&[Tok]> {
    let marker = t::CORRECTIONS.iter().filter(|m| !matches!(**m, "actually" | "wait" | "make that" | "oops")).find(|m| starts(toks, m).is_some())?;
    let rest = strip_wrapping(&toks[marker.split(' ').count()..]);
    (marker.contains(' ') || rest.is_empty() || is_verb(rest)).then_some(rest)
}

fn site_at(url: &str) -> Option<Place> {
    t::SITES.iter().filter(|s| !s.2.is_empty()).filter(|s| url == s.1 || url.starts_with(s.2)).max_by_key(|s| s.2.len())
        .map(|s| Place::Site(s.0.split('|').next().unwrap_or(s.0), s.2))
}

fn reversible(actions: &[Action]) -> bool {
    actions.iter().all(|a| match a {
        Action::OpenUrl { .. } | Action::LaunchApp { .. } | Action::OpenPath { .. } | Action::FocusWindow { .. } | Action::PreviousWindow | Action::SearchFiles { .. }
            | Action::Volume { .. } | Action::Brightness { .. } | Action::Media { .. } | Action::Scroll { .. } => true,
        Action::Window { op, .. } => *op != WindowOp::Close,
        Action::Hotkey { keys } => has(VIEW_KEYS, &keys.join("+")) || matches!(keys.as_slice(), [c, n] if c == "ctrl" && n.parse::<u8>().is_ok()),
        _ => false,
    })
}

/// Without a connector almost any command can still go on ("open youtube" + "music", "next song" + "is great"). These cannot.
fn finished(toks: &[Tok], actions: &[Action]) -> bool {
    let ws = words(strip_wrapping(toks));
    let (Some(first), Some(last)) = (ws.first(), ws.last()) else { return false };
    match actions {
        [Action::Media { op }] => *op != MediaOp::Play && has(&["pause", "skip", "stop", "play"], first) && has(&["song", "track", "music"], last),
        [Action::Volume { op: VolumeOp::Set(_) }] => has(&["set", "turn", "volume"], first) && *last == "percent",
        _ => false,
    }
}

impl Front {
    fn after(self, actions: &[Action], ctx: &DesktopContext, target: &str) -> Self {
        let current = self.ctx.as_ref().unwrap_or(ctx);
        let front = |hwnd: i64| {
            let mut c = current.clone();
            for w in &mut c.windows { w.foreground = w.hwnd == hwnd; }
            c
        };
        let opened = |name: &str, place, typing| {
            let mut c = front(OPENED);
            c.windows.insert(0, WindowInfo { hwnd: OPENED, title: name.into(), app: name.to_lowercase(), foreground: true, ..Default::default() });
            Front { ctx: Some(c), place, lost: false, typing }
        };
        let browser = |name: &str| norm(name).split(' ').any(|w| has(BROWSERS, w));
        match actions.last() {
            Some(Action::LaunchApp { name, .. }) => opened(name, if browser(name) { Place::Web } else { Place::Inside }, true),
            Some(Action::OpenUrl { url }) => opened("", if url.starts_with(t::WEB_SEARCH) { Place::Web } else { site_at(url).unwrap_or(Place::Inside) }, false),
            Some(Action::OpenPath { .. } | Action::SearchFiles { .. }) => opened("", Place::Inside, false),
            Some(Action::PreviousWindow) => opened("", Place::Inside, true),
            Some(Action::FocusWindow { hwnd, .. }) => {
                let site = t::SITES.iter().find(|s| s.0.split('|').any(|n| norm(n) == target)).map(|s| site_at(s.1).unwrap_or(Place::Inside));
                let web = current.windows.iter().any(|w| w.hwnd == *hwnd && browser(&w.app));
                Front { ctx: Some(front(*hwnd)), place: site.unwrap_or(if web { Place::Web } else { Place::Inside }), lost: false, typing: true }
            }
            Some(Action::Window { op, hwnd: Some(h) }) if current.foreground().is_some_and(|w| w.hwnd != *h) => match op {
                WindowOp::Minimize | WindowOp::Close => self,
                _ => Front { ctx: Some(front(*h)), place: Place::Inside, lost: false, typing: true },
            },
            Some(Action::Window { op: WindowOp::Minimize | WindowOp::Close, .. }) => Front { ctx: Some(front(OPENED)), place: Place::Web, lost: true, typing: false },
            Some(a) if *a == key_action("win+d") => Front { ctx: Some(front(OPENED)), place: Place::Web, lost: true, typing: false },
            Some(a) if *a == key_action("ctrl+t") => {
                let mut c = current.clone();
                for w in c.windows.iter_mut().filter(|w| w.foreground) { w.title.clear(); }
                Front { ctx: Some(c), place: Place::Web, ..self }
            }
            // Another tab, and nobody knows which page it shows.
            Some(Action::Hotkey { keys }) if matches!(keys.join("+").as_str(), "ctrl+tab" | "ctrl+shift+tab" | "ctrl+w" | "ctrl+shift+t") || matches!(keys.as_slice(), [c, n] if c == "ctrl" && n.parse::<u8>().is_ok_and(|n| n > 0)) => {
                let mut c = current.clone();
                for w in c.windows.iter_mut().filter(|w| w.foreground) { w.title.clear(); }
                Front { ctx: Some(c), place: Place::Inside, ..self }
            }
            _ => self,
        }
    }

    /// Points an action at the window the sentence means. `None` when that cannot be known in advance.
    fn aim(&self, a: Action) -> Option<Action> {
        let new = self.ctx.as_ref().and_then(|c| c.foreground()).is_some_and(|w| w.hwnd == OPENED);
        match a {
            Action::Window { op, hwnd: None | Some(OPENED) } if new || self.lost => (new && op != WindowOp::Close).then_some(Action::Window { op, hwnd: None }),
            Action::FocusWindow { hwnd: OPENED, .. } => None,
            Action::Scroll { .. } if new || self.lost => None,
            Action::TypeText { .. } if !self.typing => None,
            Action::Hotkey { keys } => {
                let combo = keys.join("+");
                (!(new || self.lost) || combo.starts_with("win+") || new && (has(VIEW_KEYS, &combo) || self.typing && combo != "ctrl+w")).then_some(Action::Hotkey { keys })
            }
            a => Some(a),
        }
    }
}

impl Brain {
    /// Whether the connector at `at` belongs to a name such as "Fun and Games". `None`: the words so far do not tell.
    fn in_name(&self, toks: &[Tok], from: usize, at: usize) -> Option<bool> {
        let mut open = false;
        for n in self.names.iter().chain(&self.app_names).map(|n| &n.key.text).chain(self.workflows.iter().map(|w| &w.0.text)).filter(|n| n.contains(" and ") || n.contains(" then ")) {
            let ws: Vec<&str> = n.split(' ').collect();
            for off in from..at {
                let heard = &toks[off..toks.len().min(off + ws.len())];
                if at - off < ws.len() && heard.iter().zip(&ws).all(|(h, w)| h.norm == *w) {
                    if heard.len() == ws.len() { return Some(true); }
                    open = true;
                }
            }
        }
        if open { None } else { Some(false) }
    }

    /// The clause that starts at `from`.
    fn next_clause(&self, toks: &[Tok], from: usize, spoken: &[&str], input: &Input, front: &Front) -> Clause {
        let text = free(&toks[from..]);
        let dictated = typing(&toks[from..]);
        let press = toks[from].norm == "press";
        let mut i = from + 1;
        while i < toks.len() {
            let link = connector(&toks[i..]);
            let paused = toks[i - 1].src != toks[i].src && spoken.get(toks[i - 1].src).is_some_and(|w| w.ends_with([',', '.', ';', '!', '?', '\u{964}', '\u{2026}']));
            let (next, strong) = match link {
                Some((n, strong)) => (i + n, strong),
                None if paused && is_verb(&toks[i..]) && t::CORRECTIONS.iter().all(|m| ends(&toks[from..i], m).is_none()) => (i, false),
                None if paused && !input.partial && self.listed(&toks[from..], i - from, front, input) => return Clause { end: i, next: i, joined: true },
                None => { i += 1; continue; }
            };
            let rest = strip_wrapping(&toks[next..]);
            let boundary = if text {
                let opening = rest.first().is_some_and(|w| has(t::NEW_CLAUSE, &w.norm));
                if !dictated && strong && opening { true }
                else if input.partial || !is_verb(rest) || !strong && (dictated || rest.len() < 2 || is_verb(&toks[i - 1..i]) || toks[from..i].iter().any(|w| has(t::QUESTION, &w.norm))) { false }
                else if free(rest) { opening && !dictated }
                else {
                    let c = self.next_clause(rest, 0, &[], input, front);
                    matches!(self.hear(&rest[..c.end], front, input), Heard::Run { guessed: false, .. })
                }
            } else if press { next == toks.len() || is_verb(rest) }
            else { link.is_none() || match self.in_name(toks, from, i) { Some(held) => !held, None => !input.partial } };
            if boundary { return Clause { end: i, next, joined: true }; }
            i = next.max(i + 1);
        }
        // "open gmail and"
        let end = (from + 1..toks.len()).find(|i| connector(&toks[*i..]).is_some_and(|(n, _)| i + n == toks.len())).filter(|_| text && !dictated).unwrap_or(toks.len());
        Clause { end, next: toks.len(), joined: false }
    }

    /// "open chrome, notepad and calculator": a comma between two names that both make sense.
    fn listed(&self, toks: &[Tok], at: usize, front: &Front, input: &Input) -> bool {
        if !has(t::SLOTS, &toks[0].norm) || retraction(&toks[at..]).is_some() { return false; }
        let to = (at + 1..toks.len()).find(|i| connector(&toks[*i..]).is_some() || toks[*i].src != toks[i - 1].src).unwrap_or(toks.len());
        let clear = |t: &[Tok]| matches!(self.hear(t, front, input), Heard::Run { guessed: false, confidence, .. } if confidence >= 0.95);
        clear(&toks[..at]) && clear(&[&toks[..1], &toks[at..to]].concat())
    }

    /// One clause, given what the clauses before it did.
    fn hear(&self, said: &[Tok], front: &Front, input: &Input) -> Heard {
        let ctx = front.ctx.as_ref().unwrap_or(input.ctx);
        let toks = match self_correct(said) { Repair::Same => said.to_vec(), Repair::To(new) => new, Repair::Nothing => return Heard::Withdrawn, Repair::Unclear => return Heard::Unclear };
        let mut toks = strip_wrapping(&toks).to_vec();
        if front.ctx.is_some() && let Some(at) = ["there", "on there", "in there", "over there", "on it", "in it", "usme", "uspe", "waha"].iter().filter_map(|p| ends(&toks, p)).min().filter(|at| *at > 1) { toks.truncate(at); }
        let cx = Cx { ctx, recent: input.recent, said: &toks, depth: 0, guessed: false };
        let named = toks.iter().any(|w| matches!(w.norm.as_str(), "and" | "then")) && !free(&toks);
        let mut guessed = false;
        let mut res = if named { self.clause(&toks, cx) } else { self.whole(toks.clone(), cx) }.map(|f| f.res);
        if matches!(res, Some(Resolution::Control { control: Control::Stop })) { return Heard::Stop; }
        if matches!(res, None | Some(Resolution::Escalate { .. })) && let Place::Site(..) = front.place {
            // "open youtube and play lofi"
            let query = after(&toks, &["play", "watch", "find", "look for"]).or_else(|| ends(&toks, "chalao").map(|at| &toks[..at]));
            if let Some(q) = query.filter(|q| !q.is_empty() && !q.iter().any(|w| has(t::POINTING, &w.norm) || has(t::DANGER, &w.norm) || has(t::NEGATION, &w.norm))) {
                let q: Vec<Tok> = [Tok::new("search"), Tok::new("for")].iter().chain(q).cloned().collect();
                res = self.search(&q, cx).map(|f| f.res);
            }
        }
        if !matches!(res, Some(Resolution::Act { .. } | Resolution::Nothing | Resolution::Clarify { .. } | Resolution::RunWorkflow { .. } | Resolution::Control { .. })) && !free(&toks) {
            // A guess may not run early, and guessing is the slowest part.
            if input.partial { return Heard::Unclear; }
            guessed = true;
            res = self.misheard(&toks, cx).map(|f| f.res);
        }
        let Some(Resolution::Act { mut actions, confidence, mut label, .. }) = res else { return Heard::Unclear };
        // "search for cats" after "open youtube" is a search there. "google cats" and "search the web for cats" are not.
        let named_web = after(&toks, &["google", "do a google search"]).is_some() || toks.iter().take(4).any(|w| has(&["web", "internet", "online", "google"], &w.norm));
        if !named_web && let [.., Action::OpenUrl { url }] = actions.as_mut_slice() && let Some(q) = url.strip_prefix(t::WEB_SEARCH) {
            match front.place {
                Place::Web => {}
                Place::Site(name, prefix) => { *url = format!("{prefix}{q}"); label = label.replacen("the web", name, 1); }
                Place::Inside => return Heard::Unclear,
            }
        }
        match actions.into_iter().map(|a| front.aim(a)).collect() { Some(actions) => Heard::Run { actions, confidence, label, guessed }, None => Heard::Unclear }
    }

    /// Reads as many commands as possible from the start of the sentence. Alternatives and doubtful hearing are left to `resolve`.
    pub fn plan(&self, input: &Input) -> Plan {
        let text = decapitalize(input.text);
        let spoken: Vec<&str> = text.split_whitespace().collect();
        let mut toks = self.prepare(&text);
        self.repair(&mut toks);
        drop_repeats(&mut toks);
        let all = || Some(input.text.trim().to_owned()).filter(|t| !t.is_empty());
        let mut done: Vec<(Command, Front, Option<&'static str>)> = Vec::new();
        let start = Front { ctx: None, place: Place::Web, lost: false, typing: true };
        let mut at = 0;
        let mut rest = None;
        while at < toks.len() {
            at += connector(&toks[at..]).map_or(0, |c| c.0);
            if !done.is_empty() && let Some(left) = retraction(&toks[at..]) {
                done.pop();
                if left.is_empty() { break; }
                at += toks[at..].iter().position(|w| w.src == left[0].src).unwrap_or(0);
            }
            // "go ahead and" is not a command followed by "and".
            while let Some(rest) = after(&toks[at..], t::LEAD) { at = toks.len() - rest.len(); }
            if at >= toks.len() { break; }
            let (front, slot) = done.last().map_or((&start, None), |d| (&d.1, d.2));
            // "volume down and a little more" is about this sentence, not about what ran before it.
            let mut recent = input.recent.clone();
            for (c, ..) in &done { recent.push(c.label.clone(), c.actions.clone()); }
            let input = &Input { recent: &recent, ..*input };
            let c = self.next_clause(&toks, at, &spoken, input, front);
            let said = &toks[at..c.end];
            let instead = !done.is_empty() && ends(said, "instead").is_some();
            let core = strip_wrapping(said);
            let phrase = canon(&words(core));
            let bare = !is_verb(core) && !free(core) && !PHRASES.exact.contains_key(&phrase);
            let mut clause = core.to_vec();
            if bare && let Some(v) = slot { clause.insert(0, Tok::new(v)); }

            let mut heard = if typing(said) {
                let to = c.end.checked_sub(1).map_or(0, |i| toks[i].src + 1);
                let words = if c.joined { spoken[..to].join(" ").trim_end_matches([',', ';']).to_owned() } else { text.clone() };
                let cx = Cx { ctx: input.ctx, recent: input.recent, said, depth: 0, guessed: false };
                // "open whatsapp and type hello to rahul": the end says to whom.
                let to = core.len().saturating_sub(3)..core.len().saturating_sub(1);
                let addressed = done.iter().any(|d| d.0.actions.iter().any(|a| matches!(a, Action::LaunchApp { .. } | Action::OpenUrl { .. }))) && core.len() > 3 && core[to].iter().any(|w| w.norm == "to");
                match Self::dictate(core, &words, cx).map(|f| f.res).filter(|_| !addressed) {
                    Some(Resolution::Act { actions, confidence, label, .. }) if front.typing => Heard::Run { actions, confidence, label, guessed: false },
                    _ => Heard::Unclear,
                }
            } else { self.hear(&clause, front, input) };
            // "notepad aur calculator band karo": the verb comes last and is not known until then.
            let verbless = bare && slot.is_none() && c.joined && {
                let cx = Cx { ctx: front.ctx.as_ref().unwrap_or(input.ctx), recent: input.recent, said, depth: 0, guessed: false };
                self.open(core, ACT, cx).is_some_and(|f| matches!(f.res, Resolution::Act { .. }))
            };
            if verbless {
                let end = if c.next < toks.len() { self.next_clause(&toks, c.next, &spoken, input, front).end } else { c.next };
                heard = match hindi_verb(&toks[c.next..end]) {
                    Some(verb) if !input.partial => self.hear(&hinglish(&[core, verb].concat()), front, input),
                    _ => Heard::Unclear,
                };
            }
            if input.asr_confidence < 0.5 && matches!(&heard, Heard::Run { actions, .. } if actions.iter().any(|a| matches!(a, Action::Window { op: WindowOp::Close, .. }))) { heard = Heard::Unclear; }
            match heard {
                Heard::Run { mut actions, confidence, label, guessed } => {
                    // A second search on the same site would take the place of the first.
                    let site = |a: &Action| match a { Action::OpenUrl { url } => t::SITES.iter().map(|s| s.2).chain([t::WEB_SEARCH]).find(|p| !p.is_empty() && url.starts_with(p) && url.len() > p.len()), _ => None };
                    if let [a] = actions.as_slice() && let Some(here) = site(a) && !instead && done.iter().any(|d| d.0.actions.iter().any(|b| b != a && site(b) == Some(here))) { actions.insert(0, key_action("ctrl+t")); }
                    let front = if instead { done.pop(); done.last().map_or(&start, |d| &d.1) } else { front }.clone();
                    let target = join(after(&clause, &["switch to", "go to", "open", "back to"]).unwrap_or(&clause));
                    let front = front.after(&actions, input.ctx, &target);
                    let early = !guessed && confidence >= ACT_EARLY && reversible(&actions);
                    let settled = early && (c.joined || finished(core, &actions));
                    let verb = t::SLOTS.iter().find(|v| hinglish(&clause).first().is_some_and(|w| w.norm == **v)).copied();
                    done.push((Command { actions, label, early, settled }, front, verb));
                }
                Heard::Withdrawn if !input.partial => {}
                Heard::Stop if !done.is_empty() => return Plan { commands: Vec::new(), rest: Some(join_raw(core)) },
                _ => {
                    // "open chrome and notepad if it rains" is one condition, not two commands.
                    if bare && core.iter().any(|w| has(t::CONDITION, &w.norm)) { done.clear(); }
                    if !done.is_empty() {
                        let lead = slot.filter(|_| bare).map(|v| format!("{v} ")).unwrap_or_default();
                        rest = Some(lead + &join_raw(&toks[at..]));
                    }
                    break;
                }
            }
            at = c.next;
        }
        let commands: Vec<Command> = done.into_iter().map(|d| d.0).collect();
        if commands.is_empty() { rest = all(); }
        Plan { commands, rest }
    }
}
