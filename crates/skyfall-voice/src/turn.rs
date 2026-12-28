//! Pure rules for one spoken turn: when it ends, and whether it may interrupt Skyfall. Time comes in as audio milliseconds.

/// The voice detector itself waits this long before it reports silence.
pub const VAD_HANGOVER_MS: u64 = 100;
const COMPLETE_MS: u64 = 250;
/// The recogniser closed the sentence itself and a second look some time into the pause agreed.
const SETTLED_MS: u64 = 420;
const OPEN_MS: u64 = 800;
const DANGLING_MS: u64 = 1200;
const WORDLESS_MS: u64 = 500;
const LONGEST_MS: u64 = 30_000;
/// After the push-to-talk key is released, the last syllable is still travelling through the audio buffers.
const RELEASE_MS: u64 = 120;

const STOP: &[&str] = &["stop", "wait", "cancel", "cancelled", "canceled", "pause", "बस", "bas"];
/// How the recognisers were seen to write "ruko" (Hindi for "stop").
const RUKO: &[&str] = &["ruko", "rukko", "rukho", "ruk", "ruco", "rucko", "ruka", "ruku", "juco", "juko", "rooko", "roko", "roka", "rokko", "жуко", "руко", "роко", "रुको", "रूको", "रुक", "रोको"];
fn is_stop(word: &str) -> bool { STOP.contains(&word) || RUKO.contains(&word) }
const FILLER: &[&str] = &["uh", "um", "hm", "hmm", "mm", "mhm", "mmhmm", "ah", "eh", "er", "erm", "oh", "ooh", "huh", "ha", "haha", "ugh", "shh", "हम्म", "अह"];
const DANGLING: &[&str] = &["and", "to", "the", "a", "an", "for", "in", "on", "of", "with", "then", "or", "from", "my", "called", "saying", "aur", "ko", "se", "ka", "ki", "ke", "phir", "और", "को", "से", "का", "की", "के"];

fn dangling(text: &str) -> bool { words(text).last().is_some_and(|w| DANGLING.contains(&w.as_str())) }

pub fn words(s: &str) -> Vec<String> {
    s.to_lowercase().replace(['\'', '’'], "")
        .split(|c: char| !(c.is_alphanumeric() || ('\u{900}'..='\u{97f}').contains(&c)))
        .filter(|w| !w.is_empty()).map(String::from).collect()
}
fn real_words(s: &str) -> Vec<String> { words(s).into_iter().filter(|w| !FILLER.contains(&w.as_str())).collect() }

/// Only a call to stop, in any spelling.
pub fn only_stop(text: &str) -> bool { let r = real_words(text); !r.is_empty() && r.iter().all(|w| is_stop(w)) }

/// One spelling for the stop commands, so that the runtime knows them whether or not a task is running.
pub fn canonical(text: String) -> String {
    let r = real_words(&text);
    if !r.is_empty() && r.iter().all(|w| RUKO.contains(&w.as_str())) { return "Ruko".into() }
    if matches!(r.iter().map(String::as_str).collect::<Vec<_>>()[..], ["cancelled" | "canceled", "that" | "it"]) { return "Cancel that".into() }
    text
}

/// Coughs, laughs and typing decode as a hesitant single "yeah" or "okay", so a lone word needs more certainty,
/// except the stop words, where a needless stop is cheaper than a missed one.
pub fn is_noise(text: &str, confidence: f32) -> bool {
    confidence < if only_stop(text) { 0.35 } else if real_words(text).len() == 1 { 0.72 } else { 0.45 }
}

/// Do these words come from our own speech? True when most of them appear in it.
pub fn is_echo(heard: &[String], spoken: &[String]) -> bool {
    let same = |a: &str, b: &str| a == b || (a.len() > 3 && strsim::jaro_winkler(a, b) > 0.88);
    let hits = heard.iter().filter(|h| spoken.iter().any(|s| same(h, s))).count();
    !heard.is_empty() && hits * 10 >= heard.len() * 6
}

/// A stop word that is not part of our own speech.
fn says_stop(heard: &[String], spoken: &[String]) -> bool { heard.iter().any(|w| is_stop(w) && !spoken.contains(w)) }

pub struct Scene<'a> {
    /// Tasks are running or Skyfall is talking, so words must earn the right to interrupt.
    pub guarded: bool,
    /// What Skyfall is saying or has just said.
    pub spoken: &'a str,
    /// The microphone is following what the speakers are playing.
    pub playback: bool,
    /// The voice matches the enrolled speaker, or nobody asked for that check.
    pub owner: bool,
    pub sensitivity: f32,
}

#[derive(Debug, PartialEq)]
pub enum Edge { Start, End }

struct Active { start: u64, last_voice: u64, text: String, complete: Option<bool>, settled: bool, interrupted: bool }

#[derive(Default)]
pub struct Turn { active: Option<Active>, release_at: Option<u64>, /** The rest of a word that the released key already ended. */ leftover: bool }

impl Turn {
    pub fn active(&self) -> bool { self.active.is_some() }
    pub fn interrupted(&self) -> bool { self.active.as_ref().is_some_and(|a| a.interrupted) }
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
            self.active = Some(Active { start: now, last_voice: now, text: String::new(), complete: None, settled: false, interrupted: false });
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
        (silence >= limit || now - a.start >= LONGEST_MS || released).then_some(Edge::End)
    }

    /// New streaming text. True exactly once, when it proves that the user is interrupting.
    pub fn partial(&mut self, text: &str, scene: &Scene) -> bool { self.words_heard(text, scene, false) }

    /// The turn is over; `Err` says why its sound was not a command. `Ok(true)` means it interrupts only now.
    pub fn end(&mut self, text: &str, scene: &Scene) -> Result<bool, &'static str> {
        let late = self.words_heard(text, scene, true);
        let interrupted = self.interrupted();
        self.active = None;
        let real = real_words(text);
        if real.is_empty() { return Err(if text.trim().is_empty() { "no words" } else { "filler" }) }
        if !scene.owner { return Err("other speaker") }
        if scene.playback && !says_stop(&real, &words(scene.spoken)) { return Err("playback") }
        if interrupted { return Ok(late) }
        if is_echo(&real, &words(scene.spoken)) { return Err("own speech") }
        Ok(false)
    }

    fn words_heard(&mut self, text: &str, scene: &Scene, last: bool) -> bool {
        let Some(a) = &mut self.active else { return false };
        if a.text != text { a.text = text.to_owned(); a.complete = None; a.settled = false }
        if a.interrupted || !scene.guarded { return false }
        let (real, spoken) = (real_words(text), words(scene.spoken));
        // The newest word of a partial may still grow ("wait" -> "waiter"), but a needless stop is cheaper than a late one.
        // Anyone may say stop; whatever they say next still has to pass `end`.
        let stop = says_stop(&real, &spoken);
        let needed = if last || scene.sensitivity >= 0.75 { 1 } else if scene.sensitivity >= 0.35 { 2 } else { 3 };
        a.interrupted = stop || (real.len() >= needed && scene.owner && !scene.playback && !is_echo(&real, &spoken));
        a.interrupted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene(spoken: &str) -> Scene<'_> { Scene { guarded: true, spoken, playback: false, owner: true, sensitivity: 0.5 } }
    fn ends_after(text: &str, hint: Option<bool>) -> u64 {
        let mut t = Turn::default();
        let idle = Scene { guarded: false, ..scene("") };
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
        assert_eq!(ends_after("", None), 500);
    }
    #[test]
    fn new_words_cancel_an_old_hint_and_voice_restarts_the_pause() {
        let mut t = Turn::default();
        let idle = Scene { guarded: false, ..scene("") };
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
        assert_eq!(t.frame(29_990, true), None);
        assert_eq!(t.frame(30_000, true), Some(Edge::End));
        t.reset(); t.frame(0, true); t.release(100, true);
        assert_eq!(t.frame(200, true), None);
        assert_eq!(t.frame(220, true), Some(Edge::End));
    }
    #[test]
    fn a_released_key_ends_one_turn_only() {
        let mut t = Turn::default();
        // Released before the detector opened: the word still counts, and its tail starts no second turn.
        t.release(100, false);
        assert_eq!(t.frame(132, true), Some(Edge::Start));
        assert_eq!(t.frame(220, true), Some(Edge::End));
        t.end("stop", &scene("")).unwrap();
        assert_eq!(t.frame(252, true), None);
        assert_eq!(t.frame(284, false), None);
        assert_eq!(t.frame(316, true), Some(Edge::Start));
        // Already silent: nothing to wait for.
        t.frame(348, false); t.release(360, false);
        assert_eq!(t.frame(380, false), Some(Edge::End));
    }
    #[test]
    fn a_closed_sentence_that_a_second_look_confirms_ends_sooner() {
        let idle = Scene { guarded: false, ..scene("") };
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
        for (heard, meant) in [("Juco.", "Ruko"), ("Roko Ruko", "Ruko"), ("रुको", "Ruko"), ("Cancelled that.", "Cancel that"), ("Open Roku.", "Open Roku."), ("Stop.", "Stop."), ("", "")] { assert_eq!(canonical(heard.into()), meant) }
    }
    #[test]
    fn only_real_words_interrupt() {
        let mut t = Turn::default();
        t.frame(0, true);
        for noise in ["", "uh", "hmm mm", "open"] { assert!(!t.partial(noise, &scene("")), "{noise}") }
        assert!(t.partial("open the", &scene("")));
        assert!(!t.partial("open the door", &scene("")), "fires once");
        assert_eq!(t.end("open the door", &scene("")), Ok(false));
    }
    #[test]
    fn stop_words_pass_at_once_unless_we_said_them() {
        for w in ["Stop", "ruko", "Wait.", "रुको"] {
            let mut t = Turn::default();
            t.frame(0, true);
            assert!(t.partial(w, &Scene { sensitivity: 0.0, playback: true, ..scene("your meeting is at five") }), "{w}");
        }
        let mut t = Turn::default();
        t.frame(0, true);
        assert!(!t.partial("stop", &scene("I will stop the music")));
    }
    #[test]
    fn echo_playback_and_noise_are_rejected() {
        let say = "I opened Chrome and searched for flights to Mumbai";
        let mut t = Turn::default();
        t.frame(0, true);
        assert!(!t.partial("opened chrome and search", &scene(say)));
        assert_eq!(t.end("opened chrome and searched for", &scene(say)), Err("own speech"));
        t.frame(0, true);
        assert_eq!(t.end("some song lyrics here", &Scene { playback: true, ..scene("") }), Err("playback"));
        t.frame(0, true);
        assert_eq!(t.end("um", &scene("")), Err("filler"));
        t.frame(0, true);
        assert_eq!(t.end(" ", &scene("")), Err("no words"));
        t.frame(0, true);
        assert!(t.partial("no close that window", &scene(say)));
    }
    #[test]
    fn a_lone_hesitant_word_is_noise() {
        assert!(is_noise("Yeah.", 0.69) && !is_noise("Yes.", 0.9) && !is_noise("ruko", 0.6) && !is_noise("chrome kholo", 0.6) && is_noise("so the", 0.4));
    }
    #[test]
    fn a_stranger_can_stop_but_not_command() {
        let stranger = || Scene { owner: false, ..scene("") };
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
        assert!(!t.partial("mute", &scene("")));
        assert_eq!(t.end("mute", &scene("")), Ok(true));
    }
    #[test]
    fn sensitivity_sets_the_number_of_words() {
        for (s, n) in [(1.0, 1), (0.5, 2), (0.0, 3)] {
            let mut t = Turn::default();
            t.frame(0, true);
            let said = ["close", "close that", "close that window"];
            assert_eq!(said.iter().position(|p| t.partial(p, &Scene { sensitivity: s, ..scene("") })).unwrap() + 1, n);
        }
    }
}
