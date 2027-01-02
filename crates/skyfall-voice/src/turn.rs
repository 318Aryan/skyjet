//! Pure rules for one spoken turn: when it ends, and whether it may interrupt Skyjet. Time comes in as audio milliseconds.

/// The voice detector itself waits this long before it reports silence.
pub const VAD_HANGOVER_MS: u64 = 100;
const COMPLETE_MS: u64 = 250;
/// The recogniser closed the sentence itself and a second look some time into the pause agreed.
const SETTLED_MS: u64 = 420;
const OPEN_MS: u64 = 800;
const DANGLING_MS: u64 = 1200;
const WORDLESS_MS: u64 = 500;
/// Only against sound that never ends: 30 seconds cut people off in the middle of a word.
const LONGEST_MS: u64 = 120_000;
/// Sound in which a reading finds no new word for this long is a fan or music, however much it resembles a voice.
/// Time alone does not tell: on a slow or hot PC a single reading can take seconds.
const STALE_MS: u64 = 2500;
/// The same when all readings are doubtful. Longer, because Hindi often is; whoever talks on begins a new turn at once.
const UNCLEAR_MS: u64 = 8000;
/// 14 dB below the loudest moment of the one who was talking: somebody further away, or a television.
const NEAR: f32 = 0.2;
/// Trailing off and an "um" are quiet too, but not for this long.
const FAR_MS: u64 = 1000;
/// So long after a turn such sound does not open the next one.
const AFTER_MS: u64 = 5000;
/// After the push-to-talk key is released, the last syllable is still travelling through the audio buffers.
const RELEASE_MS: u64 = 120;

/// How they were seen to write a short or faint "stop".
const CLIPPED: &[&str] = &["sto", "стоп", "ста"];
const STOP: &[&str] = &["stop", "wait", "cancel", "cancelled", "canceled", "pause", "बस", "bas"];
/// How the recognisers were seen to write "ruko" (Hindi for "stop").
const RUKO: &[&str] = &["ruko", "rukko", "rukho", "ruk", "ruco", "rucko", "ruka", "ruku", "juco", "juko", "rooko", "roko", "roka", "rokko", "aruko", "nahiruko", "nahiroko", "жукожу", "жуко", "руко", "роко", "रुको", "रूको", "रुक", "रोको"];
fn is_stop(word: &str) -> bool { STOP.contains(&word) || CLIPPED.contains(&word) || RUKO.contains(&word) }
const FILLER: &[&str] = &["uh", "um", "hm", "hmm", "mm", "mhm", "mmhmm", "ah", "eh", "er", "erm", "oh", "ooh", "huh", "ha", "haha", "ugh", "shh", "हम्म", "अह"];
const DANGLING: &[&str] = &["and", "to", "the", "a", "an", "for", "in", "on", "of", "with", "then", "or", "from", "my", "called", "saying", "so", "but", "because", "if", "which", "aur", "lekin", "agar", "kyunki", "ko", "se", "ka", "ki", "ke", "phir", "और", "को", "से", "का", "की", "के", "कि", "लेकिन", "अगर", "क्योंकि"];

/// The sentence goes on: it ends in a word that needs another one, or in an "uh".
fn dangling(text: &str) -> bool { words(text).last().is_some_and(|w| DANGLING.contains(&w.as_str()) || FILLER.contains(&w.as_str())) }

pub fn words(s: &str) -> Vec<String> {
    s.to_lowercase().replace(['\'', '’'], "")
        .split(|c: char| !(c.is_alphanumeric() || ('\u{900}'..='\u{97f}').contains(&c)))
        .filter(|w| !w.is_empty()).map(String::from).collect()
}
pub fn real_words(s: &str) -> Vec<String> { words(s).into_iter().filter(|w| !FILLER.contains(&w.as_str())).collect() }

/// What people say around a call to stop: "no, stop it", "arre ruko".
const WITH_STOP: &[&str] = &["no", "nahi", "nahin", "arre", "are", "hey", "please", "it", "that", "now", "skyjet", "karo", "नहीं", "अरे", "करो"];
/// Only a call to stop, in any spelling.
pub fn only_stop(text: &str) -> bool { let r = real_words(text); says_stop(&r) && r.iter().all(|w| is_stop(w) || WITH_STOP.contains(&w.as_str())) }

/// One spelling for the stop commands, so that the runtime knows them whether or not a task is running.
pub fn canonical(text: String) -> String {
    let r = real_words(&text);
    if !r.is_empty() && r.iter().all(|w| RUKO.contains(&w.as_str())) { return "Ruko".into() }
    if !r.is_empty() && r.iter().all(|w| CLIPPED.contains(&w.as_str())) { return "Stop".into() }
    if matches!(r.iter().map(String::as_str).collect::<Vec<_>>()[..], ["cancelled" | "canceled", "that" | "it"]) { return "Cancel that".into() }
    text
}

/// Coughs, laughs and typing decode as a hesitant single "yeah" or "okay", so a lone word needs more certainty,
/// except the stop words, where a needless stop is cheaper than a missed one.
pub fn is_noise(text: &str, confidence: f32) -> bool {
    confidence < if only_stop(text) { 0.35 } else if real_words(text).len() == 1 { 0.72 } else { 0.45 }
}

fn says_stop(heard: &[String]) -> bool { heard.iter().any(|w| is_stop(w)) }

pub struct Scene {
    /// A task is running, so words must earn the right to interrupt.
    pub guarded: bool,
    /// The microphone is following what the speakers are playing.
    pub playback: bool,
    /// The voice matches the enrolled speaker, or nobody asked for that check.
    pub owner: bool,
    pub sensitivity: f32,
}

#[derive(Debug, PartialEq)]
pub enum Edge { Start, End }

struct Active { start: u64, last_voice: u64, text: String, complete: Option<bool>, settled: bool, interrupted: bool, /** What was last read for sure, and since when. */ read: (Vec<String>, u64), stale: bool }

/// Tells the one who is talking from quieter voices behind them.
#[derive(Default)]
pub struct Near { peak: f32, at: u64 }
impl Near {
    pub fn hears(&mut self, now: u64, level: f32, voice: bool, active: bool) -> bool {
        if !voice { return false }
        if active { self.peak = self.peak.max(level) }
        else if now - self.at < AFTER_MS && level < self.peak * NEAR { return false }
        else { self.peak = level }
        if level >= self.peak * NEAR { self.at = now }
        now - self.at <= FAR_MS
    }
}

#[derive(Default)]
pub struct Turn { active: Option<Active>, release_at: Option<u64>, /** The rest of a word that the released key already ended. */ leftover: bool }

impl Turn {
    pub fn active(&self) -> bool { self.active.is_some() }
    pub fn interrupted(&self) -> bool { self.active.as_ref().is_some_and(|a| a.interrupted) }
    /// Something else proved it. True the first time.
    pub fn interrupt(&mut self) -> bool { self.active.as_mut().is_some_and(|a| !std::mem::replace(&mut a.interrupted, true)) }
    pub fn text(&self) -> &str { self.active.as_ref().map_or("", |a| &a.text) }
    pub fn releasing(&self) -> bool { self.active() && self.release_at.is_some() }
    pub fn started(&self) -> u64 { self.active.as_ref().map_or(0, |a| a.start) }
    /// Audio time at which the voice was last heard.
    pub fn last_voice(&self) -> u64 { self.active.as_ref().map_or(0, |a| a.last_voice) }
    pub fn reset(&mut self) { *self = Self::default() }
    /// Valid only for the partial it was made for; new words clear it.
    pub fn hint(&mut self, complete: bool) { if let Some(a) = &mut self.active { a.complete = Some(complete) } }
    /// Does a second look at this pause pay off? Only when it could end the turn early.
    pub fn may_settle(&self) -> bool {
        self.active.as_ref().is_some_and(|a| a.complete != Some(true) && a.text.trim_end().ends_with(['.', '?', '!', '।']) && words(&a.text).len() > 1 && !dangling(&a.text))
    }
    /// The key went down again: whatever is said from now on is new.
    pub fn listen(&mut self) { self.leftover = false }
    pub fn settle(&mut self) { if let Some(a) = &mut self.active { a.settled = true } }
    /// The key was released. The detector may still be about to open on the last word, so this counts without a turn too.
    /// `voice`: still talking; otherwise there is nothing left to wait for.
    pub fn release(&mut self, now: u64, voice: bool) { self.release_at = Some(if voice || !self.active() { now + RELEASE_MS } else { now }) }

    /// One detector frame ending at `now`.
    pub fn frame(&mut self, now: u64, voice: bool) -> Option<Edge> {
        self.leftover &= voice;
        let released = self.release_at.is_some_and(|t| now >= t);
        if released { self.release_at = None }
        let Some(a) = &mut self.active else {
            if !voice || self.leftover { return None }
            self.active = Some(Active { start: now, last_voice: now, text: String::new(), complete: None, settled: false, interrupted: false, read: (vec![], now), stale: false });
            return Some(Edge::Start);
        };
        if voice { a.last_voice = now; a.settled = false }
        // The detector reports silence late, so the real pause is already this long.
        let silence = if voice { 0 } else { now - a.last_voice + VAD_HANGOVER_MS };
        let limit = match a.complete {
            _ if real_words(&a.text).is_empty() => WORDLESS_MS,
            Some(true) => COMPLETE_MS,
            _ if dangling(&a.text) => DANGLING_MS,
            _ if a.settled => SETTLED_MS,
            _ => OPEN_MS,
        };
        self.leftover = released && voice;
        (silence >= limit || now - a.start >= LONGEST_MS || released || a.stale).then_some(Edge::End)
    }

    /// New streaming text. True exactly once, when it proves that the user is interrupting.
    pub fn partial(&mut self, text: &str, scene: &Scene) -> bool { self.words_heard(text, scene, false) }

    /// The turn is over; `Err` says why its sound was not a command. `Ok(true)` means it interrupts only now.
    pub fn end(&mut self, text: &str, scene: &Scene) -> Result<bool, &'static str> {
        let late = self.words_heard(text, scene, true);
        self.active = None;
        let real = real_words(text);
        if real.is_empty() { return Err(if text.trim().is_empty() { "no words" } else { "filler" }) }
        if !scene.owner { return Err("other speaker") }
        if scene.playback && !says_stop(&real) { return Err("playback") }
        Ok(late)
    }

    /// Someone else talks since `at`, so this turn ends with the next frame.
    pub fn over(&mut self, at: u64) { if let Some(a) = &mut self.active { a.last_voice = at; a.stale = true } }

    /// The cloud heard new words, however doubtful they are here.
    pub fn heard(&mut self, now: u64) { if let Some(a) = &mut self.active { a.read.1 = now } }
    /// All sound up to `now` has been read, and this is what it says. A doubtful reading proves neither new words nor, for a while, their absence.
    pub fn looked(&mut self, now: u64, text: &str, sure: bool) {
        let Some(a) = &mut self.active else { return };
        if !sure { a.stale = now - a.read.1 >= UNCLEAR_MS; return }
        // "Hands?" after "hands." is no new word.
        let read = real_words(text);
        if a.read.0 != read { a.read = (read, now) }
        a.stale = now - a.read.1 >= STALE_MS;
    }
    fn words_heard(&mut self, text: &str, scene: &Scene, last: bool) -> bool {
        let Some(a) = &mut self.active else { return false };
        if a.text != text { a.text = text.to_owned(); a.complete = None; a.settled = false }
        if a.interrupted || !scene.guarded { return false }
        let real = real_words(text);
        // The newest word of a partial may still grow ("wait" -> "waiter"), but a needless stop is cheaper than a late one.
        // Anyone may say stop; whatever they say next still has to pass `end`.
        let stop = says_stop(&real);
        let needed = if last || scene.sensitivity >= 0.75 { 1 } else if scene.sensitivity >= 0.35 { 2 } else { 3 };
        a.interrupted = stop || (real.len() >= needed && scene.owner && !scene.playback);
        a.interrupted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene() -> Scene { Scene { guarded: true, playback: false, owner: true, sensitivity: 0.5 } }
    fn ends_after(text: &str, hint: Option<bool>) -> u64 {
        let mut t = Turn::default();
        let idle = Scene { guarded: false, ..scene() };
        assert_eq!(t.frame(1000, true), Some(Edge::Start));
        t.partial(text, &idle);
        if let Some(h) = hint { t.hint(h) }
        (1..).map(|i| i * 10).find(|d| t.frame(1000 + d, false) == Some(Edge::End)).unwrap() + VAD_HANGOVER_MS
    }

    #[test]
    fn endpoint_follows_the_words() {
        assert_eq!(ends_after("open chrome", Some(true)), 250);
        assert_eq!(ends_after("open chrome", Some(false)), 800);
        assert_eq!(ends_after("open chrome", None), 800);
        assert_eq!(ends_after("open chrome and", Some(false)), 1200);
        assert_eq!(ends_after("write to Rahul uh.", None), 1200);
        assert_eq!(ends_after("", None), 500);
    }
    #[test]
    fn new_words_cancel_an_old_hint_and_voice_restarts_the_pause() {
        let mut t = Turn::default();
        let idle = Scene { guarded: false, ..scene() };
        t.frame(0, true);
        t.partial("open", &idle); t.hint(true);
        t.partial("open notepad", &idle);
        assert_eq!(t.frame(300, false), None);
        t.frame(600, true);
        assert_eq!(t.frame(1200, false), None);
        assert_eq!(t.frame(1300, false), Some(Edge::End));
    }
    #[test]
    fn endless_sound_and_key_release_end_the_turn() {
        let mut t = Turn::default();
        t.frame(0, true);
        for (n, at) in (2_000..119_990).step_by(2_000).enumerate() { t.partial(&"a ".repeat(n), &scene()); assert_eq!(t.frame(at, true), None, "{at}"); }
        t.partial("more", &scene());
        assert_eq!(t.frame(119_990, true), None);
        assert_eq!(t.frame(120_000, true), Some(Edge::End));
        t.reset(); t.frame(0, true); t.release(100, true);
        assert_eq!(t.frame(200, true), None);
        assert_eq!(t.frame(220, true), Some(Edge::End));
    }
    #[test]
    fn a_fan_or_a_television_does_not_keep_a_turn_open() {
        // The same words for as long as the sound lasts.
        let mut t = Turn::default();
        t.frame(0, true); t.partial("can you see my hands", &scene()); t.frame(1_000, true);
        // Not while nothing has been read: that is a slow PC.
        assert!((1_032..9_000).step_by(32).all(|at| t.frame(at, true).is_none()));
        for (at, text, sure, ends) in [(9_000, "can you see my hands now", true, false), (11_000, "can you see my hands now um we", false, false), (11_400, "", false, false), (11_500, "can you see my hands now?", true, true)] {
            t.looked(at, text, sure);
            assert_eq!(t.frame(at + 32, true) == Some(Edge::End), ends, "{at}");
        }
        // Nothing but doubtful readings, with and without words from the cloud.
        for (cloud, ends) in [(None, 8_200), (Some(5_000), 13_200)] {
            t.reset(); t.frame(0, true);
            let end = (200..60_000).step_by(1_000).find(|at| { if cloud == Some(*at - 200) { t.heard(*at - 200) } t.looked(*at, "um we mm", false); t.frame(*at, true) == Some(Edge::End) });
            assert_eq!(end, Some(ends));
        }
        // Quiet talk after the user's own voice is silence, and opens no turn right afterwards. A pause for breath is not.
        let mut n = Near::default();
        assert!(n.hears(6_000, 0.1, true, false) && n.hears(6_500, 0.3, true, true));
        assert!(n.hears(7_400, 0.03, true, true) && n.hears(7_450, 0.2, true, true));
        assert!(!n.hears(8_500, 0.03, true, true) && !n.hears(9_500, 0.03, true, false));
        assert!(n.hears(9_600, 0.1, true, false) && n.hears(20_000, 0.01, true, false));
    }
    #[test]
    fn a_turn_ends_at_once_when_someone_else_takes_over() {
        let mut t = Turn::default();
        t.frame(0, true); t.partial("open chrome and", &scene()); t.frame(900, true); t.over(300);
        assert_eq!((t.frame(932, false), t.last_voice()), (Some(Edge::End), 300));
    }
    #[test]
    fn a_released_key_ends_one_turn_only() {
        let mut t = Turn::default();
        // Released before the detector opened: the word still counts, and its tail starts no second turn.
        t.release(100, false);
        assert_eq!(t.frame(132, true), Some(Edge::Start));
        assert_eq!(t.frame(220, true), Some(Edge::End));
        t.end("stop", &scene()).unwrap();
        assert_eq!(t.frame(252, true), None);
        assert_eq!(t.frame(284, false), None);
        assert_eq!(t.frame(316, true), Some(Edge::Start));
        // Already silent: nothing to wait for.
        t.frame(348, false); t.release(360, false);
        assert_eq!(t.frame(380, false), Some(Edge::End));
    }
    #[test]
    fn a_closed_sentence_that_a_second_look_confirms_ends_sooner() {
        let idle = Scene { guarded: false, ..scene() };
        let mut t = Turn::default();
        for (text, may) in [("Turn on Bluetooth.", true), ("Turn on Bluetooth", false), ("Send it to.", false), ("Okay.", false)] {
            t.frame(0, true); t.partial(text, &idle);
            assert_eq!(t.may_settle(), may, "{text}");
        }
        t.partial("Turn on Bluetooth.", &idle); t.settle();
        assert_eq!(t.frame(310, false), None);
        assert_eq!(t.frame(320, false), Some(Edge::End));
        t.partial("Turn on Bluetooth.", &idle); t.settle(); t.frame(330, true);
        assert_eq!(t.frame(700, false), None, "the voice came back");
    }
    #[test]
    fn stop_commands_get_one_spelling() {
        for (heard, meant) in [("Juco.", "Ruko"), ("Roko Ruko", "Ruko"), ("Nahiroko", "Ruko"), ("sto", "Stop"), ("Store", "Store"), ("रुको", "Ruko"), ("Cancelled that.", "Cancel that"), ("Open Roku.", "Open Roku."), ("Stop.", "Stop."), ("", "")] { assert_eq!(canonical(heard.into()), meant) }
    }
    #[test]
    fn only_real_words_interrupt() {
        let mut t = Turn::default();
        t.frame(0, true);
        for noise in ["", "uh", "hmm mm", "open"] { assert!(!t.partial(noise, &scene()), "{noise}") }
        assert!(t.partial("open the", &scene()));
        assert!(!t.partial("open the door", &scene()), "fires once");
        assert_eq!(t.end("open the door", &scene()), Ok(false));
    }
    #[test]
    fn stop_words_pass_at_once() {
        for (text, only) in [("No, stop it!", true), ("arre ruko", true), ("no, not that", false), ("stop the video", false), ("bus stop", false), ("non-stop", false)] { assert_eq!(only_stop(text), only, "{text}"); }
        for w in ["Stop", "ruko", "Wait.", "रुको"] {
            let mut t = Turn::default();
            t.frame(0, true);
            assert!(t.partial(w, &Scene { sensitivity: 0.0, playback: true, ..scene() }), "{w}");
        }
    }
    #[test]
    fn playback_and_noise_are_rejected() {
        let mut t = Turn::default();
        t.frame(0, true);
        assert_eq!(t.end("some song lyrics here", &Scene { playback: true, ..scene() }), Err("playback"));
        t.frame(0, true);
        assert_eq!(t.end("um", &scene()), Err("filler"));
        t.frame(0, true);
        assert_eq!(t.end(" ", &scene()), Err("no words"));
        t.frame(0, true);
        assert!(t.partial("no close that window", &scene()));
    }
    #[test]
    fn a_lone_hesitant_word_is_noise() {
        assert!(is_noise("Yeah.", 0.69) && !is_noise("Yes.", 0.9) && !is_noise("ruko", 0.6) && !is_noise("chrome kholo", 0.6) && is_noise("so the", 0.4));
    }
    #[test]
    fn a_stranger_can_stop_but_not_command() {
        let stranger = || Scene { owner: false, ..scene() };
        let mut t = Turn::default();
        t.frame(0, true);
        assert!(!t.partial("delete all my files", &stranger()));
        assert_eq!(t.end("delete all my files", &stranger()), Err("other speaker"));
        t.frame(0, true);
        assert!(t.partial("stop", &stranger()));
        assert_eq!(t.end("stop and delete it", &stranger()), Err("other speaker"));
    }
    #[test]
    fn a_single_word_counts_once_the_turn_is_over() {
        let mut t = Turn::default();
        t.frame(0, true);
        assert!(!t.partial("mute", &scene()));
        assert_eq!(t.end("mute", &scene()), Ok(true));
    }
    #[test]
    fn sensitivity_sets_the_number_of_words() {
        for (s, n) in [(1.0, 1), (0.5, 2), (0.0, 3)] {
            let mut t = Turn::default();
            t.frame(0, true);
            let said = ["close", "close that", "close that window"];
            assert_eq!(said.iter().position(|p| t.partial(p, &Scene { sensitivity: s, ..scene() })).unwrap() + 1, n);
        }
    }
}
