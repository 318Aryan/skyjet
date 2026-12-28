//! Tokens, spoken numbers and "sounds or looks like" similarity.

#[derive(Clone, Debug, PartialEq)]
pub struct Tok {
    /// Lower case, no punctuation.
    pub norm: String,
    /// As written, minus surrounding punctuation.
    pub raw: String,
    /// Index of the whitespace-separated word this came from.
    pub src: usize,
}

impl Tok {
    pub fn new(word: &str) -> Self { Self { norm: word.to_lowercase(), raw: word.into(), src: usize::MAX } }
}

/// Some recognisers write everything in capitals.
pub fn decapitalize(text: &str) -> String {
    let shouting = text.chars().filter(|c| c.is_uppercase()).count() > 3 && !text.chars().any(char::is_lowercase);
    if shouting { text.to_lowercase() } else { text.to_owned() }
}

pub fn devanagari(s: &str) -> bool { s.contains(|c| matches!(c, '\u{900}'..='\u{97f}')) }

/// Roman spelling of a Devanagari word, close enough for `fold` and `Key`: "क्रोम" is "krom", "थोड़ा" is "thoda".
fn romanise(word: &str) -> String {
    const LETTERS: &[(&str, &str)] = &[("क", "k"), ("ख", "kh"), ("ग", "g"), ("घ", "gh"), ("ङ", "n"), ("च", "ch"), ("छ", "chh"), ("ज", "j"), ("झ", "jh"), ("ञ", "n"), ("ट", "t"), ("ठ", "th"),
        ("ड", "d"), ("ढ", "dh"), ("ण", "n"), ("त", "t"), ("थ", "th"), ("द", "d"), ("ध", "dh"), ("न", "n"), ("प", "p"), ("फ", "f"), ("ब", "b"), ("भ", "bh"), ("म", "m"), ("य", "y"), ("र", "r"),
        ("ल", "l"), ("ळ", "l"), ("व", "v"), ("श", "sh"), ("ष", "sh"), ("स", "s"), ("ह", "h"), ("\u{958}", "k"), ("\u{959}", "kh"), ("\u{95a}", "g"), ("\u{95b}", "z"), ("\u{95c}", "d"), ("\u{95d}", "dh"), ("\u{95e}", "f")];
    const VOWELS: &[(&str, &str)] = &[("अआाऑॉ", "a"), ("इईिी", "i"), ("उऊुू", "u"), ("एऍॅे", "e"), ("ऐै", "ai"), ("ओो", "o"), ("औौ", "au"), ("ऋृ", "ri")];
    // Each piece: roman letters, and whether an unwritten "a" may follow.
    let mut out: Vec<(String, bool)> = Vec::new();
    for c in word.replace("ज\u{93c}", "\u{95b}").chars() {
        let s = c.to_string();
        if let Some((_, r)) = LETTERS.iter().find(|l| l.0 == s) { out.push(((*r).into(), true)); }
        else if let Some((_, r)) = VOWELS.iter().find(|v| v.0.contains(c)) {
            if let Some(l) = out.last_mut() { l.1 = false; }
            out.push(((*r).into(), false));
        }
        else if c == '\u{94d}' { if let Some(l) = out.last_mut() { l.1 = false; } }
        else if matches!(c, '\u{901}' | '\u{902}') {
            if let Some(l) = out.last_mut().filter(|l| l.1) { l.0.push('a'); l.1 = false; }
            out.push(("n".into(), false));
        }
        else if let '\u{966}'..='\u{96f}' = c { out.push(((c as u32 - 0x966).to_string(), false)); }
        else if c.is_ascii_alphanumeric() { out.push((s, false)); }
    }
    let vowel = |s: &str| s.ends_with(['a', 'e', 'i', 'o', 'u']);
    let mut roman = String::new();
    for i in 0..out.len() {
        roman.push_str(&out[i].0);
        // The unwritten vowel is silent at the end of a word, and between a vowel and a syllable with a written vowel ("agla").
        let silent = i + 1 == out.len() || vowel(&roman[..roman.len() - out[i].0.len()]) && !out[i + 1].1 && out.get(i + 2).is_some_and(|n| vowel(&n.0));
        if out[i].1 && (!silent || i == 0 && out.len() == 1) { roman.push('a'); }
    }
    roman
}

pub fn tokenize(text: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    for (src, word) in text.split_whitespace().enumerate() {
        if devanagari(word) {
            for part in word.split(|c: char| c.is_ascii_punctuation() && c != '%' || "\u{964}\u{965}\u{2026}".contains(c)).filter(|p| !p.is_empty()) {
                let n = romanise(part);
                if !n.is_empty() { out.push(Tok { norm: n, raw: part.trim_end_matches('%').into(), src }); }
                if part.ends_with('%') { out.push(Tok { norm: "percent".into(), raw: "%".into(), src }); }
            }
            continue;
        }
        let edge = |c: char| !c.is_alphanumeric() && !"%+#&".contains(c);
        let raw = word.trim_matches(edge);
        let low = raw.to_lowercase().replace(['\'', '\u{2019}'], "");
        let mut push = |norm: &str, raw: &str| if !norm.is_empty() { out.push(Tok { norm: norm.into(), raw: raw.into(), src }) };
        if low.contains("://") || (low.contains('.') && low.chars().any(char::is_alphabetic)) { push(&low, raw); continue; }
        let parts: Vec<&str> = low.split(|c: char| !c.is_alphanumeric() && !"%+#&.".contains(c)).filter(|p| !p.is_empty()).collect();
        let raws: Vec<&str> = raw.split(|c: char| !c.is_alphanumeric() && !"%+#&.'\u{2019}".contains(c)).filter(|p| !p.is_empty()).collect();
        // "o-open"
        let stutter = |i: usize| parts.get(i + 1).is_some_and(|n| n.len() > parts[i].len() && parts[i].len() <= 3 && n.starts_with(parts[i]));
        let stutters = (0..parts.len()).any(stutter);
        for (i, p) in parts.iter().enumerate() {
            if stutter(i) { continue; }
            // "lo-fi" stays one word when it is written out again.
            let whole = parts.len() == raws.len() && !raw.contains(['%', '+']) && !stutters;
            let r = if whole && i == 0 { raw } else if whole { "" } else { raws.get(i).copied().unwrap_or(p) };
            match *p {
                "&" => push("and", r),
                p if p.ends_with('%') => { push(p.trim_end_matches('%'), r.trim_end_matches('%')); push("percent", "percent"); }
                p if p.contains('+') => {
                    push(p.trim_matches('+'), r);
                    for _ in p.matches('+') { push("plus", ""); }
                }
                p => push(p, r),
            }
        }
    }
    out
}

pub fn norm(text: &str) -> String { join(&tokenize(text)) }
pub fn join(t: &[Tok]) -> String { t.iter().map(|t| t.norm.as_str()).collect::<Vec<_>>().join(" ") }
pub fn join_raw(t: &[Tok]) -> String { t.iter().map(|t| t.raw.as_str()).filter(|r| !r.is_empty()).collect::<Vec<_>>().join(" ") }

const UNITS: &[&str] = &["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen",
    "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
const TENS: &[&str] = &["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
const OTHER: &[(&str, u32)] = &[("half", 50), ("quarter", 25), ("max", 100), ("maximum", 100), ("full", 100), ("hundred", 100), ("minimum", 0), ("min", 0),
    ("fourty", 40), ("das", 10), ("bees", 20), ("tees", 30), ("tis", 30), ("bis", 20), ("chalis", 40), ("pachas", 50), ("pachaas", 50), ("saath", 60), ("sath", 60), ("sattar", 70),
    ("assi", 80), ("nabbe", 90), ("sau", 100), ("aadha", 50), ("aadhi", 50)];

/// Reads a number at the start of `t`. Returns it with the number of words used.
pub fn number(t: &[&str]) -> Option<(u32, usize)> {
    let first = *t.first()?;
    if let Ok(n) = first.parse() { return Some((n, 1)); }
    if let Some(i) = TENS.iter().position(|w| *w == first) {
        let tens = (i as u32 + 2) * 10;
        return Some(match t.get(1).and_then(|n| UNITS[1..10].iter().position(|w| w == n)) { Some(u) => (tens + u as u32 + 1, 2), None => (tens, 1) });
    }
    if matches!(first, "one" | "a") && t.get(1) == Some(&"hundred") { return Some((100, 2)); }
    if let Some(i) = UNITS.iter().position(|w| *w == first) { return Some((i as u32, 1)); }
    OTHER.iter().find(|(w, _)| *w == first).map(|(_, n)| (*n, 1))
}

/// A crude Metaphone: consonant skeleton, plus the final vowel so that "flip" and "Flipi" stay apart.
fn sound(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = match c.as_slice() { ['k', 'n', ..] | ['w', 'r', ..] => 1, _ => 0 };
    while i < c.len() {
        let next = c.get(i + 1).copied().unwrap_or(' ');
        let (code, used) = match (c[i], next) {
            ('c', 'h') if c.get(i + 2) == Some(&'r') => ("k", 2),
            ('c' | 's', 'h') => ("x", 2),
            ('p', 'h') => ("f", 2),
            ('g', 'h') if i > 0 => ("", 2),
            ('c', 'e' | 'i' | 'y') | ('s' | 'z', _) => ("s", 1),
            ('c' | 'k' | 'q', _) => ("k", 1),
            ('x', _) => ("ks", 1),
            ('g' | 'j', _) => ("j", 1),
            ('t' | 'd', _) => ("t", 1),
            ('v' | 'w', _) => ("v", 1),
            ('h', _) if i == 0 => ("h", 1),
            ('a' | 'e' | 'i' | 'o' | 'u', _) if i == 0 => ("a", 1),
            ('a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'h', _) => ("", 1),
            (ch, _) => { if !out.ends_with(ch) { out.push(ch); } i += 1; continue; }
        };
        if !code.is_empty() && !out.ends_with(code) { out.push_str(code); }
        i += used;
    }
    let ends = |e: &[&str]| e.iter().any(|e| s.ends_with(e));
    if ends(&["y", "i", "ee", "ie"]) { out.push('I') }
    else if ends(&["o", "ow", "oh"]) { out.push('O') }
    else if ends(&["a", "ah"]) { out.push('A') }
    else if ends(&["u", "oo", "ew"]) { out.push('U') }
    out
}

/// Spelling variants of a romanised Hindi word share this: long vowels, aspiration, v/w and j/z are written many ways.
pub fn fold(w: &str) -> String {
    let w = w.replace("chh", "C").replace("ch", "C").replace("ee", "i").replace("oo", "u").replace("zy", "z").replace("jy", "z");
    let mut c: Vec<char> = w.chars().filter(|c| *c != 'h').map(|c| match c { 'w' => 'v', 'j' => 'z', 'e' | 'y' => 'i', c => c }).collect();
    c.dedup();
    c.into_iter().collect()
}

/// Sounds that recognisers and accents mix up: p/b, m/n, an r or w that only colours a vowel, and the t of "next".
fn blurred(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let vowel = |i: usize| c.get(i).is_some_and(|c| "aeiouy".contains(*c));
    let mut kept: String = c.iter().enumerate().filter(|(i, c)| **c != 'r' || vowel(i + 1)).map(|(i, c)| match c { 'b' => 'p', 'm' if i > 0 => 'n', c => *c }).collect();
    if kept.ends_with("xt") || kept.ends_with("kst") { kept.pop(); }
    let bare: Vec<char> = kept.chars().collect();
    let silent_w = |i: usize| bare[i] == 'w' && !bare.get(i + 1).is_some_and(|c| "aeiouy".contains(*c));
    let mut out = sound(&(0..bare.len()).filter(|i| !silent_w(*i)).map(|i| bare[i]).collect::<String>());
    // The mark `sound` leaves for a final vowel is not for one before a dropped r.
    if s.ends_with('r') && out.ends_with(char::is_uppercase) { out.pop(); }
    // With two consonants or fewer the vowel has to agree too: "moot" is "mute", "made" is not.
    if out.len() <= 2 && let Some(at) = kept.find(|c| "aeiou".contains(c)) {
        let v = &kept[at..];
        out.push(if v.starts_with("oo") || v.starts_with('u') { 'u' } else if v.starts_with('o') || v.starts_with("au") || v.starts_with("aw") { 'o' } else { v.as_bytes()[0] as char });
    }
    out
}

/// A name prepared for comparison.
#[derive(Clone, Debug)]
pub struct Key { pub text: String, pub compact: String, blur: String, squeezed: Vec<char>, sound: Vec<char>, grams: Vec<(char, char)> }

impl Key {
    pub fn new(text: &str) -> Self {
        let text = norm(text);
        let compact: String = text.split(' ').collect();
        let mut squeezed: Vec<char> = compact.chars().collect();
        squeezed.dedup();
        let mut grams: Vec<_> = squeezed.windows(2).map(|w| (w[0], w[1])).collect();
        grams.sort_unstable();
        Self { blur: blurred(&compact), sound: sound(&compact).chars().collect(), text, compact, squeezed, grams }
    }
    /// Looser than `same_sound`. Only for matching against a short closed list.
    /// `least` is the share of letters that must agree as well: "under" and "unmute" also blur together.
    pub fn blurs_with(&self, o: &Key, least: f32) -> bool { self.blur == o.blur && closeness(&self.squeezed, &o.squeezed) >= least }
    /// `similarity` with a text that is seldom close, such as a window title: skips preparing it when the lengths already rule it out.
    pub fn similarity_to(&self, text: &str) -> f32 {
        let mut n = 0;
        let mut last = ' ';
        for c in text.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()) { if c != last { n += 1; last = c; } }
        if n > self.squeezed.len() * 2 { return 0.0; }
        self.similarity(&Key::new(text))
    }
    pub fn same_sound(&self, o: &Key) -> bool { self.sound == o.sound }

    /// 1.0 only when equal apart from spacing.
    pub fn similarity(&self, o: &Key) -> f32 {
        if self.compact == o.compact { return 1.0; }
        let (a, b) = (self.squeezed.len(), o.squeezed.len());
        if a == 0 || b == 0 || a > b * 2 || b > a * 2 { return 0.0; }
        // The best this pair could reach. Callers ignore anything below 0.6, and this skips most of the work.
        let dice = dice(&self.grams, &o.grams);
        // Recognisers rarely get the first sound wrong.
        let first = if self.sound.first() == o.sound.first() { 0.0 } else { 0.12 };
        let sounds = if first > 0.0 { 0.25 - first } else { 0.33 };
        if 0.5 * a.min(b) as f32 / a.max(b) as f32 + 0.25 * dice + sounds < 0.6 { return 0.0; }
        let heard = 0.25 * closeness(&self.sound, &o.sound);
        // Again with the real sound score: letters cost the most to compare.
        if 0.5 * a.min(b) as f32 / a.max(b) as f32 + 0.25 * dice + heard + 0.08 < 0.6 { return 0.0; }
        let s = 0.5 * closeness(&self.squeezed, &o.squeezed) + 0.25 * dice + heard;
        let same = self.same_sound(o);
        if same && self.sound.len() >= 3 { return (s + 0.08).min(0.97); }
        // One wrong letter in "word" is a different word; in "photoshop" it is a typo.
        let short = if !same && a.min(b) <= 4 { 0.08 } else { 0.0 };
        (s - first - short).clamp(0.0, 0.97)
    }
}

fn dice(a: &[(char, char)], b: &[(char, char)]) -> f32 {
    let (mut i, mut j, mut hit) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Equal => { hit += 1; i += 1; j += 1; }
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    2.0 * hit as f32 / (a.len() + b.len()).max(1) as f32
}

/// 1 - edit distance / longer length, where swapping two neighbours is one edit.
fn closeness(a: &[char], b: &[char]) -> f32 {
    let n = b.len() + 1;
    let (mut before, mut prev, mut row) = (vec![0; n], (0..n).collect::<Vec<usize>>(), vec![0; n]);
    for i in 1..=a.len() {
        row[0] = i;
        for j in 1..n {
            row[j] = (prev[j] + 1).min(row[j - 1] + 1).min(prev[j - 1] + (a[i - 1] != b[j - 1]) as usize);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] { row[j] = row[j].min(before[j - 2] + 1); }
        }
        std::mem::swap(&mut before, &mut prev);
        std::mem::swap(&mut prev, &mut row);
    }
    1.0 - prev[b.len()] as f32 / a.len().max(b.len()).max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hindi_spellings_fold_together() {
        for (a, b) in [("awaaj", "awaz"), ("pichhla", "pichla"), ("jyada", "zyada"), ("niche", "neeche"), ("oopar", "upar")] { assert_eq!(fold(a), fold(b)); }
        for (a, b) in [("nice", "neeche"), ("roko", "ruko"), ("today", "thoda")] { assert_ne!(fold(a), fold(b)); }
    }

    #[test]
    fn devanagari_reads_as_roman() {
        for (d, r) in [("क्रोम", "krom"), ("खोलो।", "kholo"), ("थोड़ा", "thoda"), ("बंद", "band"), ("अगला", "agla"), ("मत", "mat"), ("नहीं", "nahin"), ("कितना", "kitna"), ("३०", "30"), ("ज़्यादा", "zyada"), ("आवाज़", "avaz")] {
            assert_eq!(norm(d), r, "{d}");
        }
    }

    #[test]
    fn numbers() {
        assert_eq!(number(&["fifty", "five"]), Some((55, 2)));
        assert_eq!(number(&["50"]), Some((50, 1)));
        assert_eq!(number(&["one", "hundred"]), Some((100, 2)));
        assert_eq!(number(&["fish"]), None);
    }

    #[test]
    fn similarity_separates_names() {
        let s = |a, b| Key::new(a).similarity(&Key::new(b));
        assert_eq!(s("note pad", "Notepad"), 1.0);
        assert!(s("crome", "chrome") > 0.8 && s("slak", "slack") > 0.75);
        assert!(s("slate", "slack") < 0.7 && s("door", "word") < 0.6);
        let blurs = |a, b| Key::new(a).blurs_with(&Key::new(b), 0.39);
        for (a, b) in [("paws", "pause"), ("necks", "next"), ("moot", "mute"), ("oben", "open"), ("wolume", "volume"), ("scrawl", "scroll")] { assert!(blurs(a, b), "{a} {b}"); }
        for (a, b) in [("made", "mute"), ("pass", "pause"), ("need", "next"), ("door", "down"), ("under", "unmute")] { assert!(!blurs(a, b), "{a} {b}"); }
        assert!(Key::new("flip pee").same_sound(&Key::new("Flipi")) && !Key::new("flip").same_sound(&Key::new("Flipi")));
    }

    #[test]
    fn tokens() {
        assert_eq!(norm("o-open 50% Notepad++, please!"), "open 50 percent notepad plus plus please");
        assert_eq!(norm("What's github.com?"), "whats github.com");
    }
}
