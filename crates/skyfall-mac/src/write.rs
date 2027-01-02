//! Text for the field with the keyboard. macOS corrects the spelling of what is typed, also of names and words in other languages. So the text
//! is put there through Accessibility where the field takes it. Either way it is read again, before a Return may send it, and repaired once.
use crate::{ax::{self, Ax}, input, poll};
use anyhow::{Result, ensure};
use skyfall_core::Permit;
use std::{sync::atomic::{AtomicBool, Ordering::SeqCst}, time::Duration};

/// For the trial of fields that take only keys.
pub static KEYS_ONLY: AtomicBool = AtomicBool::new(false);

const ENDS: [char; 3] = ['\n', '\r', '\t'];

/// The field as it was, and what was selected in it, in UTF-16 units as macOS counts them.
struct Spot { e: Ax, text: Vec<u16>, from: usize, to: usize }

/// Types only into `target`, which the caller has looked at.
pub fn write(target: i64, text: &str, permit: &Permit) -> Result<()> {
    let hands = permit.takeovers();
    for line in text.replace("\r\n", "\n").split_inclusive(ENDS) {
        let words = line.trim_end_matches(ENDS);
        let spot = Spot::now();
        input::still(target, hands, permit)?;
        if !words.is_empty() {
            let put = match &spot { Some(s) if !KEYS_ONLY.load(SeqCst) => s.put(target, words, hands, permit)?, _ => false };
            if !put { input::type_text(target, words, permit)?; }
            if let Some(s) = &spot { s.repair(target, words, put, hands, permit)?; }
        }
        if words.len() == line.len() { continue; }
        input::still(target, hands, permit)?;
        input::type_text(target, &line[words.len()..], permit)?;
        // Return ends the last word, which may be corrected only now.
        if let Some(s) = spot.filter(|_| line.ends_with('\n') && !words.is_empty()) { s.repair(target, line, false, hands, permit)?; }
    }
    Ok(())
}

impl Spot {
    fn now() -> Option<Self> {
        let e = ax::focused().filter(|e| !e.secure())?;
        let (text, (from, n)) = (e.content()?, e.selection()?);
        (from + n <= text.len()).then_some(Self { e, text, from, to: from + n })
    }
    fn with(&self, words: &str) -> Vec<u16> { self.text[..self.from].iter().copied().chain(words.encode_utf16()).chain(self.text[self.to..].iter().copied()).collect() }

    /// Word by word, so that it can be stopped. False if the field does not take it.
    fn put(&self, target: i64, words: &str, hands: u64, permit: &Permit) -> Result<bool> {
        if !self.e.settable("AXSelectedText") { return Ok(false); }
        let mut at = self.from;
        for (n, word) in words.split_inclusive(' ').enumerate() {
            input::still(target, hands, permit)?;
            if let Err(e) = self.e.replace_selection(word) { return if n == 0 { Ok(false) } else { Err(e) }; }
            at += word.encode_utf16().count();
            if n == 0 && !poll(Duration::from_millis(300), || self.e.content().is_some_and(|t| t != self.text || t == self.with(word))) { return Ok(false); }
            let _ = self.e.select(at, 0);
        }
        Ok(true)
    }

    fn holds(&self, from: usize, n: usize) -> bool { self.e.select(from, n).is_ok() && poll(Duration::from_millis(500), || self.e.selection() == Some((from, n))) }

    fn repair(&self, target: i64, words: &str, put: bool, hands: u64, permit: &Permit) -> Result<()> {
        // The correction comes a moment after the key.
        if !put { std::thread::sleep(Duration::from_millis(250)); }
        let want = self.with(words);
        if poll(Duration::from_millis(250), || self.e.content().as_ref() == Some(&want)) { return Ok(()); }
        let wrong = || self.e.content().and_then(|now| corrected(&now, &self.text[..self.from], words, &self.text[self.to..]));
        if wrong().is_none() { return Ok(()); }
        input::still(target, hands, permit)?;
        // Moving the cursor ends the last word, and macOS corrects it only then, which moves the cursor again. So that comes first.
        if self.e.select(self.from, 0).is_err() { return Ok(()); }
        std::thread::sleep(Duration::from_millis(250));
        input::still(target, hands, permit)?;
        // Only what is surely selected is replaced: anywhere else the words would stand there twice.
        if let Some(n) = wrong() && self.holds(self.from, n) { let _ = self.e.replace_selection(words); }
        let end = || Some(self.e.content()?.len().checked_sub(self.text.len() - self.to)?);
        poll(Duration::from_millis(250), || self.e.content().as_ref() == Some(&want));
        ensure!(end().is_some_and(|end| self.holds(end, 0)), "macOS changed the spelling, and the cursor could not be put back after it; look at the text before going on");
        Ok(())
    }
}

/// How long what stands between the two parts is, if it is `words` with another spelling. What a field does to a number or a date is its own business.
fn corrected(now: &[u16], before: &[u16], words: &str, after: &[u16]) -> Option<usize> {
    let middle = now.strip_prefix(before)?.strip_suffix(after)?;
    let there = String::from_utf16(middle).ok()?;
    let digits = |s: &str| s.contains(|c: char| c.is_numeric());
    let (a, b) = (words.split_whitespace().collect::<Vec<_>>(), there.split_whitespace().collect::<Vec<_>>());
    (words != there && !a.is_empty() && a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| a == b || !digits(a) && !digits(b))).then_some(middle.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_another_spelling_is_repaired() {
        let u = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        let n = |now: &str, words: &str| corrected(&u(now), &u("😀 a "), words, &u(" z"));
        assert_eq!(n("😀 a from Skyler, नमस्ते z", "from Skyjet, नमस्ते"), Some(u("from Skyler, नमस्ते").len()));
        assert_eq!(n("😀 a “hi” z", "\"hi\""), Some(4));
        assert_eq!(n("😀 a same z", "same"), None);
        assert_eq!(n("😀 a 01/02 z", "1/2"), None, "a date");
        assert_eq!(n("", "sent"), None, "sent and gone");
        assert_eq!(n("😀 a one two z", "one"), None, "somebody else wrote there too");
    }
}
