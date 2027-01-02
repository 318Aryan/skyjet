//! "Every day at 9 open Gmail": what the user wants done later, understood without an AI, kept in the store and run while Skyjet is open and the PC unlocked.
//! Only `handle` and `requested` lead here, with the user's own words. No tool of the AI, no rule and no workflow does.
use super::*;

const KIND: &str = "schedule";
/// Minutes.
const DAY: i64 = 24 * 60;
const COUNTDOWN: Duration = Duration::from_secs(10);
/// Mouse and keyboard have to rest this long before a task offers to start.
const QUIET: Duration = Duration::from_secs(20);
/// Between one offer and the next.
const APART: Duration = Duration::from_secs(10);
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

// ---- time: minutes since 1970 as the clock on the wall counts them, so 9 stays 9 in summer time and in another country ----

/// What this PC's clock shows now, and a clock that nobody sets.
pub fn clock() -> (i64, Instant) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (number(t.wYear.into(), t.wMonth.into(), t.wDay.into()) * DAY + i64::from(t.wHour) * 60 + i64::from(t.wMinute), Instant::now())
}
/// Somebody is signed in here and the screen is not locked. If Windows does not say, nothing is started.
pub fn here() -> bool {
    use windows::Win32::System::RemoteDesktop::*;
    let (mut p, mut n) = (windows::core::PWSTR::null(), 0);
    if let Err(e) = unsafe { WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut p, &mut n) } { tracing::warn!("lock state: {e}"); return false; }
    if p.is_null() { return false; }
    let open = n as usize >= size_of::<WTSINFOEXW>() && {
        let s = unsafe { p.0.cast::<WTSINFOEXW>().read_unaligned().Data.WTSInfoExLevel1 };
        s.SessionState == WTSActive && s.SessionFlags == WTS_SESSIONSTATE_UNLOCK as i32
    };
    unsafe { WTSFreeMemory(p.0.cast()) };
    open
}
/// The days from 1970 to a date, and back.
fn number(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let of_year = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + of_year - 719_468
}
fn date(day: i64) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let z = day + 719_468;
    let era = z.rem_euclid(146_097);
    let year = (era - era / 1_460 + era / 36_524 - era / 146_096) / 365;
    let rest = era - (365 * year + year / 4 - year / 100);
    let m = (5 * rest + 2) / 153;
    format!("{}, {} {}", DAYS[weekday(day)], rest - (153 * m + 2) / 5 + 1, MONTHS[((m + 2) % 12) as usize])
}
fn weekday(day: i64) -> usize { (day + 3).rem_euclid(7) as usize }
fn hands(at: i64) -> String { format!("{}:{:02} {}", (at / 60 + 11) % 12 + 1, at % 60, if at < DAY / 2 { "am" } else { "pm" }) }

/// `days`: a bit for each weekday, Monday first. `on`: once, on that day. `since`: when it was asked for. `done`: dealt with up to here.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Plan { ask: String, at: i64, days: u8, on: Option<i64>, since: i64, done: i64 }
impl Plan {
    fn on_day(&self, day: i64) -> bool { self.on.map_or((self.days >> weekday(day)) & 1 == 1, |on| on == day) }
    fn last(&self, until: i64) -> Option<i64> {
        if let Some(on) = self.on { return Some(on * DAY + self.at).filter(|t| *t <= until); }
        (0..=7).map(|n| (until.div_euclid(DAY) - n) * DAY + self.at).find(|t| *t <= until && self.on_day(t.div_euclid(DAY)))
    }
    fn next(&self, now: i64) -> Option<i64> {
        if let Some(on) = self.on { return Some(on * DAY + self.at).filter(|t| *t > now); }
        (0..=7).map(|n| (now.div_euclid(DAY) + n) * DAY + self.at).find(|t| *t > now && self.on_day(t.div_euclid(DAY)))
    }
    /// The latest time before today that was missed, and today's if it has come and nothing was done about it.
    fn due(&self, now: i64) -> (Option<i64>, Option<i64>) {
        // A PC whose battery is flat starts years ago, until it has asked for the time.
        if now + 2 * DAY < self.since { return (None, None); }
        let midnight = now - now.rem_euclid(DAY);
        let open = |t: &i64| *t > self.done;
        (self.last(midnight - 1).filter(open), self.last(now).filter(|t| *t >= midnight).filter(open))
    }
    fn when(&self) -> String {
        let days = match (self.on, self.days) {
            (Some(on), _) => format!("On {}", date(on)),
            (_, 127) => "Every day".into(),
            (_, 31) => "Every weekday".into(),
            (_, days) => format!("Every {}", DAYS.iter().enumerate().filter(|(n, _)| (days >> n) & 1 == 1).map(|(_, d)| *d).collect::<Vec<_>>().join(" and ")),
        };
        format!("{days} at {}", hands(self.at))
    }
    /// How it is shown, also on the Memory page.
    fn key(&self) -> String { format!("{}: {}", self.when(), self.ask) }
}

// ---- understanding -------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part { Morning, Afternoon, Evening, Night }
/// What was said about the time. `clock`: in minutes, and whether it was said on 24 hours.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Said { every: bool, days: u8, date: Option<i64>, clock: Option<(i64, bool)>, pm: Option<bool>, part: Option<Part> }

#[derive(Debug, PartialEq)]
enum Heard { List, /** Which one, by time and by words in it. `all`: every one that fits. `halt`: the word was "stop". */ Drop { said: Said, words: Vec<String>, all: bool, halt: bool }, Make(Said, String) }

/// What a question of ours is about; the next words answer it.
pub(super) enum Open { Time(Said, String), Keep(Plan), Which(Vec<(i64, Plan)>) }

fn has(list: &str, w: &str) -> bool { list.split_whitespace().any(|l| same_letters(l, w)) }
/// Where each word begins, and the word without signs. "9:30" and "a.m." stay one.
fn tokens(text: &str) -> Vec<(usize, String)> {
    text.split_whitespace().map(|w| {
        let plain = if w.contains(|c: char| c.is_ascii_digit()) { w.to_lowercase().replace("a.m", "am").replace("p.m", "pm").trim_matches(|c: char| !c.is_alphanumeric()).to_owned() } else { spoken_words(w).concat() };
        (w.as_ptr() as usize - text.as_ptr() as usize, plain)
    }).filter(|(_, w)| !w.is_empty()).collect()
}
/// "9", "9:30", "21:00", "9pm", "nine", "nau": minutes, whether that is on 24 hours, and am or pm.
fn hour(w: &str) -> Option<(i64, bool, Option<bool>)> {
    const WORDS: [&str; 12] = ["one ek एक", "two do दो", "three teen तीन", "four char chaar चार", "five paanch panch पांच पाँच", "six chhe che छह छः", "seven saat सात", "eight aath आठ", "nine nau नौ", "ten das दस", "eleven gyarah ग्यारह", "twelve barah baarah बारह"];
    if let Some(n) = WORDS.iter().position(|l| has(l, w)) { return Some((n as i64 * 60 + 60, false, None)); }
    let (n, pm) = match (w.strip_suffix("am"), w.strip_suffix("pm")) { (Some(n), _) => (n, Some(false)), (_, Some(n)) => (n, Some(true)), _ => (w, None) };
    let (h, m) = n.split_once([':', '.']).map_or((n, None), |(h, m)| (h, Some(m)));
    let digits = |s: &str, l: std::ops::RangeInclusive<usize>| (l.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<i64>().ok()).flatten();
    let (hours, minutes) = (digits(h, 1..=2)?, m.map_or(Some(0), |m| digits(m, 2..=2))?);
    if hours > 23 || minutes > 59 || pm.is_some() && !(1..=12).contains(&hours) { return None; }
    Some((hours * 60 + minutes, hours > 12 || h.starts_with('0'), pm))
}
fn named_day(w: &str) -> Option<usize> {
    const NAMES: [&str; 7] = ["monday somvaar somvar somwar सोमवार", "tuesday mangalvaar mangalvar mangalwar मंगलवार", "wednesday budhvaar budhvar budhwar बुधवार", "thursday guruvaar guruvar guruwar गुरुवार",
        "friday shukravaar shukravar shukrawar शुक्रवार", "saturday shanivaar shanivar shaniwar शनिवार", "sunday ravivaar ravivar raviwar itvaar itwar रविवार इतवार"];
    NAMES.iter().position(|l| has(l, w))
}
fn part(w: &str) -> Option<Part> {
    [("morning subah सुबह", Part::Morning), ("afternoon dopahar दोपहर", Part::Afternoon), ("evening shaam sham शाम", Part::Evening), ("night raat रात", Part::Night)].into_iter().find(|(l, _)| has(l, w)).map(|(_, p)| p)
}
/// Reads the time that the words begin with, and how many words that took. `loose`: a bare number is a time too.
fn read(words: &[(usize, String)], loose: bool) -> (Said, usize) {
    const DAILY: &str = "day din दिन";
    const MARKS: &str = "am pm o'clock oclock o’clock baje बजे";
    let w = |i: usize| words.get(i).map_or("", |w| w.1.as_str());
    let (mut s, mut i, mut end, mut at) = (Said::default(), 0, 0, loose);
    while i < words.len() {
        let one = w(i);
        let plural = one.strip_suffix('s').and_then(named_day);
        let set = |s: &mut Said, days: u8| { s.every = true; s.days |= days; };
        let mut took = 1;
        if has("every each har हर", one) && (has(DAILY, w(i + 1)) || has("weekday weekend", w(i + 1)) || named_day(w(i + 1)).is_some() || part(w(i + 1)).is_some()) { s.every = true; }
        else if has("everyday daily roz rozana रोज़ रोज़ाना", one) || s.every && s.days == 0 && has(DAILY, one) { set(&mut s, 127); }
        else if has("weekdays", one) || s.every && has("weekday", one) { set(&mut s, 31); }
        else if has("weekends", one) || s.every && has("weekend", one) { set(&mut s, 96); }
        else if let Some(d) = plural { set(&mut s, 1 << d); }
        else if let Some(d) = named_day(one) { s.days |= 1 << d; }
        else if has("today aaj आज", one) { s.date = Some(0); }
        else if one == "tonight" { (s.date, s.part) = (Some(0), Some(Part::Night)); }
        else if has("tomorrow kal कल", one) { s.date = Some(1); }
        else if let Some(p) = part(one) { s.part = Some(p); }
        else if s.clock.is_none() && has("noon midnight", one) { s.clock = Some((if one == "noon" { DAY / 2 } else { 0 }, true)); }
        else if s.clock.is_some() && has(MARKS, one) { match one { "am" => s.pm = Some(false), "pm" => s.pm = Some(true), _ => {} } }
        else if s.clock.is_none() && let Some((t, n)) = {
            let (skip, more) = match (one, w(i + 1)) { ("half", "past") => (2, 30), ("quarter", "past") => (2, 15), ("quarter", "to") => (2, -15), _ if has("saadhe sadhe साढ़े", one) => (1, 30), _ if has("sava savaa सवा", one) => (1, 15), _ if has("paune पौने", one) => (1, -15), _ => (0, 0) };
            hour(w(i + skip)).and_then(|(t, exact, pm)| {
                // "At 9 30".
                let (t, n) = match w(i + skip + 1).parse::<i64>() { Ok(m @ 0..60) if more == 0 && t % 60 == 0 && w(i + skip + 1).len() == 2 => (t + m, skip + 2), _ => (t + more, skip + 1) };
                // "Quarter to one".
                let t = if t < 60 && !exact { t + DAY / 2 } else { t };
                (at || s.every || pm.is_some() || w(i + skip).contains(':') || has(MARKS, w(i + n))).then_some(((t, exact, pm), n))
            })
        } { (s.clock, s.pm, took) = (Some((t.0, t.1)), t.2, n); }
        // These count only with what follows them.
        else if has("at on in the this ko को", one) || one == "and" && s.days != 0 && (named_day(w(i + 1)).is_some() || w(i + 1).strip_suffix('s').and_then(named_day).is_some()) { at = loose || one == "at"; i += 1; continue; }
        else { break; }
        at = loose;
        i += took;
        end = i;
    }
    if s.every && s.days == 0 { s.days = 127; }
    (s, end)
}
impl Said {
    /// The time of the day in minutes, or the two that it may be.
    fn minutes(&self) -> Result<i64, [i64; 2]> {
        let (t, exact) = self.clock.unwrap_or_default();
        if exact { return Ok(t); }
        let both = [t % (DAY / 2), t % (DAY / 2) + DAY / 2];
        let fits = |t: i64| match self.part { None => true, Some(Part::Morning) => (60..12 * 60).contains(&t), Some(Part::Afternoon) => (12 * 60..18 * 60).contains(&t), Some(Part::Evening) => t >= 16 * 60,
            // The night after Monday is Tuesday already, so with a weekday that is asked.
            Some(Part::Night) => t >= 18 * 60 || t < 5 * 60 && (self.days == 0 || self.days == 127) };
        match (self.pm, self.part) {
            (Some(pm), _) => Some(both[usize::from(pm)]).filter(|t| fits(*t)).ok_or(both),
            (None, Some(_)) => match both.map(fits) { [true, false] => Ok(both[0]), [false, true] => Ok(both[1]), _ => Err(both) },
            // Every day at 9 is the morning; every day at 6 can be either.
            (None, None) if self.every && (8 * 60..12 * 60).contains(&both[0]) => Ok(both[0]),
            _ => Err(both),
        }
    }
    /// What an answer adds.
    fn add(&mut self, a: Said) {
        if a.clock.is_some() {
            // "Every evening", and then "at 6".
            if self.clock.is_some() || a.pm.is_some() || a.part.is_some() { (self.pm, self.part) = (a.pm, a.part); }
            self.clock = a.clock;
        } else { if a.pm.is_some() { (self.pm, self.part) = (a.pm, None); } if a.part.is_some() { (self.pm, self.part) = (None, a.part); } }
        if a.every || a.days != 0 || a.date.is_some() { (self.every, self.days, self.date) = (a.every, a.days, a.date); }
    }
    fn fits(&self, p: &Plan, today: i64) -> bool {
        let time = self.clock.is_none_or(|(t, exact)| if exact || self.pm.is_some() || self.part.is_some() { self.minutes() == Ok(p.at) } else { t % (DAY / 2) == p.at % (DAY / 2) });
        let days = if self.every { p.days == self.days } else { self.days == 0 || (p.on.map_or(p.days, |on| 1 << weekday(on)) & self.days) != 0 };
        time && days && self.date.is_none_or(|d| p.on_day(today + d))
    }
}

/// Whether the words begin with when something is to be done.
pub(super) fn begins(text: &str) -> bool { let (all, skip) = begin(text); let s = read(&all[skip..], false).0; s.every || s.clock.is_some() }
fn begin(text: &str) -> (Vec<(usize, String)>, usize) {
    let all = tokens(text);
    let skip = all.iter().take_while(|w| has("skyjet hey ok okay please so and", &w.1)).count();
    (all, skip)
}
fn heard(text: &str) -> Option<Heard> {
    const NAMES: &str = "scheduled schedule schedules";
    const AROUND: &str = "the my that all both one ones task tasks for of at on in is please now";
    let (all, skip) = begin(text);
    let words = &all[skip..];
    if words.iter().any(|w| has("scheduled schedules", &w.1)) && words.iter().all(|w| has("what what's whats which is are have do i you we got show list see tell me kya kaunse kaun hai hain dikhao batao", &w.1) || has(NAMES, &w.1) || has(AROUND, &w.1)) { return Some(Heard::List); }
    if words.first().is_some_and(|w| has("stop delete cancel remove unschedule", &w.1)) {
        let (mut said, mut others, mut i) = (Said::default(), vec![], 1);
        while i < words.len() {
            let (s, n) = if has(NAMES, &words[i].1) || has(AROUND, &words[i].1) { (Said::default(), 1) } else { read(&words[i..], true) };
            if n == 0 { others.push(words[i].1.clone()); }
            said.add(s);
            i += n.max(1);
        }
        let any = |list: &str| words.iter().any(|w| has(list, &w.1));
        let timed = said.clock.is_some() || said.every || said.days != 0;
        if any(NAMES) || timed && any("one ones task tasks") { return Some(Heard::Drop { said, words: others, all: any("all both"), halt: words[0].1 == "stop" }); }
        return None;
    }
    let (said, n) = read(words, false);
    if (said.every || said.clock.is_some()) && n < words.len() {
        // "At 9 I have a meeting", "9 baje ki flight".
        const NONE: &str = "is are was were does did i we he she they it there ka ki ke wala wali wale vala vali vale का की के वाला वाली वाले or till until to except";
        const THINGS: &str = "meeting meetings appointment event calendar reservation booking table ticket tickets alarm मीटिंग अलार्म";
        let rest = &words[n..];
        let (first, second) = (rest[0].1.as_str(), rest.get(1).map_or("", |w| w.1.as_str()));
        let asks = has("can could will would", first) && second != "you" || !said.every && has("what what's when where who why how which", first);
        // "On Monday at 10 add a meeting" is the time of the meeting.
        let event = rest.iter().any(|w| has(THINGS, &w.1)) && !has("open join start show check read", first);
        return (!has(NONE, first) && !asks && !event).then(|| Heard::Make(said, text[rest[0].0..].trim().to_owned()));
    }
    // "Open Gmail every day at 9", but not "tell Rahul I swim every day at 9".
    if !words.first().is_some_and(|w| has("open launch start play close mute unmute check show", &w.1)) || words.iter().any(|w| has("if whether when which that how what who where tell say write type", &w.1)) { return None; }
    (1..words.len()).find_map(|i| { let (s, n) = read(&words[i..], false); (i + n == words.len() && s.every && s.clock.is_some()).then(|| Heard::Make(s, text[words[0].0..words[i].0].trim().trim_end_matches(',').to_owned())) })
}

// ---- keeping -------------------------------------------------------------------------------------------------

/// The task that offers to start: its question, its place in the store, when it was due, and since when nobody has touched or said anything.
struct Due { id: u64, item: i64, time: i64, quiet: Option<Instant> }
#[derive(Default)]
pub(super) struct Clerk { due: Option<Due>, rest: Option<Instant> }

impl Runtime {
    fn plans(&self) -> Vec<(i64, Plan)> { self.store.list(KIND).unwrap_or_default().into_iter().filter_map(|i| Some((i.id, serde_json::from_str(&i.value).ok()?))).collect() }

    /// Deals with words about what is scheduled. False if they are about something else.
    pub(super) fn about_schedules(self: &Arc<Self>, text: &str, spoken: bool) -> bool {
        // Only while a task offers to start: at any other time these words mean nothing by themselves.
        if ["not now", "no not now", "not now please", "later", "abhi nahi", "abhi nahin", "अभी नहीं", "baad mein", "बाद में"].iter().any(|n| same_words(n, text)) && self.not_now() { self.say("user", text); return true; }
        let asked = { let mut i = lock(&self.inner); let open = i.open.take(); if i.clarify.is_some() { Some(open) } else { None } };
        match asked {
            Some(Some(open)) => return self.answered_open(open, text),
            // A question of somebody else.
            Some(None) => return false,
            None => {}
        }
        let Some(h) = heard(text) else { return false };
        // A video can say such a sentence too. Words that are not surely the user's are asked about.
        let sure = !spoken || names_us(text) || self.voice().is_some_and(|v| v.verifies_speaker()) || { let i = lock(&self.inner); i.fresh || i.attentive.is_some_and(|t| Instant::now() < t) };
        match h {
            Heard::List => {
                self.accept(text);
                let now = (self.hooks.clock)().0;
                let mut all = self.plans();
                all.sort_by_key(|p| p.1.next(now));
                let all: Vec<String> = all.iter().map(|p| p.1.key()).collect();
                self.say("notice", &if all.is_empty() { "Nothing is scheduled. Say for example: every day at 9 open Gmail.".into() } else { format!("Scheduled:\n{}", all.join("\n")) });
            }
            Heard::Drop { said, words, all, halt } => {
                // What runs or is about to start is what is to stop.
                if halt && said == Said::default() && (lock(&self.inner).running() || self.offered().is_some()) { self.accept(text); self.stop(); return true; }
                let (plans, today) = (self.plans(), (self.hooks.clock)().0.div_euclid(DAY));
                if plans.is_empty() { return false; }
                let fit: Vec<_> = plans.into_iter().filter(|(_, p)| said.fits(p, today) && { let w = spoken_words(&p.ask); words.iter().all(|x| w.contains(x)) }).collect();
                if fit.is_empty() && !words.is_empty() { return false; }
                self.accept(text);
                if fit.is_empty() { self.say("notice", "Nothing is scheduled then. Say \"what is scheduled\" to see all of it."); }
                else if sure && (all || fit.len() == 1) { self.drop_plans(&fit); }
                else { self.question("Which one should I delete?", fit.iter().map(|p| p.1.key()).collect(), Open::Which(fit)); }
            }
            Heard::Make(said, ask) => {
                let request = sounds_like_a_request(&ask) || self.rule_for(&ask).is_some() || matches!(self.resolve(&ask, &[], 1.0, false), Resolution::Act { .. } | Resolution::RunWorkflow { .. });
                if !request && !said.every { return false; }
                self.accept(text);
                self.plan_it(said, ask, sure && request);
            }
        }
        true
    }
    fn accept(&self, text: &str) {
        { let mut i = lock(&self.inner); (i.early, i.last_partial, i.clarify, i.fresh) = (None, None, None, false); }
        self.drop_guess();
        self.attend();
        self.say("user", text);
    }
    fn question(&self, question: &str, options: Vec<String>, open: Open) {
        { let mut i = lock(&self.inner); i.clarify = Some((question.to_owned(), options.clone())); i.open = Some(open); }
        self.emit(UiEvent::Clarify { question: question.to_owned(), options });
    }
    fn answered_open(&self, open: Open, text: &str) -> bool {
        let r = self.resolve(text, &[], 1.0, false);
        if matches!(r, Resolution::Control { control: Control::Deny }) { self.accept(text); self.say("notice", "Nothing was changed."); return true; }
        match open {
            Open::Time(mut said, ask) => {
                let (all, skip) = begin(text);
                let (more, n) = read(&all[skip..], true);
                if n > 0 && skip + n == all.len() { self.accept(text); said.add(more); self.plan_it(said, ask, true); return true; }
            }
            Open::Keep(p) => if matches!(r, Resolution::Control { control: Control::Approve }) { self.accept(text); self.keep_plan(&p); return true; },
            Open::Which(mut all) => {
                let words = spoken_words(text);
                all.retain(|(_, p)| { let key = spoken_words(&p.key()); words.iter().all(|w| has("the one ones task at", w) || key.contains(w)) });
                if all.len() == 1 { self.accept(text); self.drop_plans(&all); return true; }
            }
        }
        // They want something else.
        lock(&self.inner).clarify = None;
        false
    }
    fn plan_it(&self, said: Said, ask: String, sure: bool) {
        if ask.chars().count() > 900 { self.say("notice", "That is too long to schedule. Please say it in fewer words."); return; }
        if said.clock.is_none() { return self.question("At what time?", vec![], Open::Time(said, ask)); }
        let at = match said.minutes() { Ok(t) => t, Err(both) => { let both = both.map(hands); return self.question(&format!("At {} or {}?", both[0], both[1]), both.to_vec(), Open::Time(said, ask)); } };
        let now = (self.hooks.clock)().0;
        let today = now.div_euclid(DAY);
        let mut p = Plan { ask, at, days: said.days, on: None, since: now, done: now };
        if !said.every {
            // Tonight at 1 is tomorrow.
            let late = i64::from(said.part == Some(Part::Night) && at < 5 * 60);
            let Some(next) = (match said.date { Some(d) => Some((today + d + late) * DAY + at), None => Plan { days: if p.days == 0 { 127 } else { p.days }, ..p.clone() }.next(now) }) else { return };
            if next <= now { self.say("notice", &format!("{} has passed already today, so nothing was scheduled.", hands(at))); return; }
            (p.on, p.days) = (Some(next.div_euclid(DAY)), 0);
        }
        if sure { self.keep_plan(&p); } else { self.question(&format!("Should I schedule this? {}", p.key()), vec!["Yes".into(), "No".into()], Open::Keep(p)); }
    }
    fn keep_plan(&self, p: &Plan) {
        let kept = serde_json::to_string(p).map_err(anyhow::Error::from).and_then(|v| self.store.put(KIND, &p.key(), &v));
        let first = p.next((self.hooks.clock)().0).filter(|_| p.on.is_none()).map(|t| format!(" First time: {}.", date(t.div_euclid(DAY)))).unwrap_or_default();
        self.say("notice", &match kept { Ok(_) => format!("Scheduled. {}.{first} It runs only while Skyjet is open and the PC is on and unlocked.", p.key().trim_end_matches('.')), Err(e) => format!("This could not be scheduled: {e:#}") });
    }
    fn drop_plans(&self, all: &[(i64, Plan)]) {
        let gone: Vec<String> = all.iter().filter(|(id, _)| self.store.delete(*id).unwrap_or(false)).map(|p| p.1.key()).collect();
        self.say("notice", &if gone.len() < all.len() { "Not everything could be deleted. Please look at the Memory page.".into() } else { format!("No longer scheduled: {}", gone.join("; ")) });
    }

    // ---- running ---------------------------------------------------------------------------------------------

    /// The question with which a task offers to start, if it is open.
    fn offered(&self) -> Option<u64> { lock(&self.approvals).waiting.as_ref().filter(|w| w.0.task && w.1.is_none()).map(|w| w.0.id) }
    /// Esc. True if there was something to say "not now" to.
    pub fn not_now(&self) -> bool { let id = self.offered(); if let Some(id) = id { self.answer(id, false); } id.is_some() }

    /// No task and no recording.
    fn vacant(&self) -> bool { self.at_rest() && !self.rehearsal.load(SeqCst) && { let i = lock(&self.inner); i.recording.is_none() && i.guess.is_none() } }

    /// Called twice a second.
    pub(super) fn tend_schedules(self: &Arc<Self>) {
        let mut clerk = lock(&self.clerk);
        let clerk = &mut *clerk;
        let ((now, at), all) = ((self.hooks.clock)(), self.plans());
        if let Some(due) = clerk.due.take() {
            let plan = all.into_iter().find(|p| p.0 == due.item).map(|p| p.1);
            clerk.due = self.look_at_offer(due, plan, now, at);
            if clerk.due.is_none() { clerk.rest = Some(at + APART); }
            return;
        }
        let mut today = vec![];
        for (id, mut p) in all {
            // The clock was ahead when it last ran, by more than a journey explains.
            if p.done > now + 2 * DAY && p.since <= now + 2 * DAY { p.done = now; let _ = self.note(id, &p); }
            let (missed, due) = p.due(now);
            if missed.is_none() && due.is_none() { continue; }
            // Told and made up for only when the user is back.
            if !(self.hooks.here)() { return; }
            if let Some(t) = missed {
                if !self.settled(id, &mut p, t) { continue; }
                self.say("notice", &format!("Skipped: \"{}\" of {} at {}. Skyjet could not run it that day.", p.ask, date(t.div_euclid(DAY)), hands(p.at)));
            }
            if let Some(t) = due { today.push((t, id, p)); }
        }
        let Some((time, item, p)) = today.into_iter().min_by_key(|d| d.0) else { return };
        if clerk.rest.is_some_and(|r| at < r) || !self.vacant() || lock(&self.inner).talking() || (self.hooks.since_user_input)().is_some_and(|d| d < QUIET) { return; }
        let info = ApprovalInfo { id: self.id(), reason: format!("Scheduled for {}", hands(p.at)), detail: p.ask, at: None, seconds: Some(COUNTDOWN.as_secs() as u32), task: true };
        {
            let mut g = lock(&self.approvals);
            if g.waiting.is_some() { return; }
            (g.waiting, g.since) = (Some((info.clone(), None)), Some(Instant::now()));
        }
        clerk.due = Some(Due { id: info.id, item, time, quiet: Some(at) });
        self.emit(info.event());
    }

    /// One look at the offer. None when it is over.
    fn look_at_offer(self: &Arc<Self>, mut due: Due, plan: Option<Plan>, now: i64, at: Instant) -> Option<Due> {
        let free = plan.is_some() && self.vacant() && (self.hooks.here)();
        let busy = (self.hooks.since_user_input)().is_some_and(|d| d < HANDS_OFF) || lock(&self.inner).talking();
        let go = {
            let mut g = lock(&self.approvals);
            // A step that needs a yes may have taken its place.
            let (info, answer) = g.waiting.as_mut().filter(|w| w.0.id == due.id)?;
            let go = match *answer {
                Some(a) => Some(a),
                _ if !free => None,
                None if !busy && due.quiet.is_some_and(|q| at.saturating_duration_since(q) >= COUNTDOWN) => Some(true),
                None => {
                    // Ten seconds without a hand or a voice, from the beginning each time.
                    if busy == due.quiet.is_some() {
                        due.quiet = (!busy).then_some(at);
                        info.seconds = due.quiet.map(|_| COUNTDOWN.as_secs() as u32);
                        let e = info.event();
                        drop(g);
                        self.emit(e);
                    }
                    return Some(due);
                }
            };
            g.waiting = None;
            go
        };
        self.emit(UiEvent::ApprovalClosed { id: due.id });
        // Something else came between, so it offers itself again later.
        let (Some(go), Some(mut p)) = (go, plan) else { return None };
        if go && !free { return None; }
        // Noted before it starts: rather not done than done twice.
        if !self.settled(due.item, &mut p, due.time) { self.say("notice", &format!("\"{}\" was not started, because that could not be noted.", p.ask)); return None; }
        if go {
            // Nobody answered what was asked before.
            { let mut i = lock(&self.inner); (i.clarify, i.open) = (None, None); }
            let me = self.clone();
            std::thread::spawn(move || me.handle(&p.ask, &[], 1.0, None, true));
        } else {
            let next = p.next(now).map(|t| format!(" Next time: {} at {}.", date(t.div_euclid(DAY)), hands(p.at))).unwrap_or_default();
            self.say("notice", &format!("Not done now: \"{}\".{next}", p.ask));
        }
        None
    }
    /// What was due then is dealt with. False if the user has deleted it meanwhile or it could not be written.
    fn settled(&self, id: i64, p: &mut Plan, time: i64) -> bool {
        if p.on.is_some() { return self.store.delete(id).unwrap_or(false); }
        p.done = time;
        self.note(id, p)
    }
    fn note(&self, id: i64, p: &Plan) -> bool { serde_json::to_string(p).is_ok_and(|v| self.store.change(id, &v).unwrap_or(false)) }
}

#[cfg(test)]
#[path = "schedule_tests.rs"]
mod tests;
