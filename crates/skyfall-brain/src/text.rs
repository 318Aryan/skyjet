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

pub fn tokenize(text: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    for (src, word) in text.split_whitespace().enumerate() {
        let edge = |c: char| !c.is_alphanumeric() && !"%+#&".contains(c);
        let raw = word.trim_matches(edge);
        let low = raw.to_lowercase().replace(['\'', '\u{2019}'], "");
        let mut push = |norm: &str, raw: &str| if !norm.is_empty() { out.push(Tok { norm: norm.into(), raw: raw.into(), src }) };
        if low.contains("://") || (low.contains('.') && low.chars().any(char::is_alphabetic)) { push(&low, raw); continue; }
        let parts: Vec<&str> = low.split(|c: char| !c.is_alphanumeric() && !"%+#&.".contains(c)).filter(|p| !p.is_empty()).collect();
        let raws: Vec<&str> = raw.split(|c: char| !c.is_alphanumeric() && !"%+#&.'\u{2019}".contains(c)).filter(|p| !p.is_empty()).collect();
        for (i, p) in parts.iter().enumerate() {
            // "o-open"
            if parts.get(i + 1).is_some_and(|n| n.len() > p.len() && p.len() <= 3 && n.starts_with(p)) { continue; }
            let r = raws.get(i).copied().unwrap_or(p);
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
    ("fourty", 40), ("das", 10), ("bees", 20), ("tees", 30), ("chalis", 40), ("pachas", 50), ("pachaas", 50), ("saath", 60), ("sattar", 70),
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

/// A name prepared for comparison.
#[derive(Clone, Debug)]
pub struct Key { pub text: String, pub compact: String, squeezed: Vec<char>, sound: Vec<char>, grams: Vec<(char, char)> }

impl Key {
    pub fn new(text: &str) -> Self {
        let text = norm(text);
        let compact: String = text.split(' ').collect();
        let mut squeezed: Vec<char> = compact.chars().collect();
        squeezed.dedup();
        let mut grams: Vec<_> = squeezed.windows(2).map(|w| (w[0], w[1])).collect();
        grams.sort_unstable();
        Self { sound: sound(&compact).chars().collect(), text, compact, squeezed, grams }
    }
    pub fn same_sound(&self, o: &Key) -> bool { self.sound == o.sound }

    /// 1.0 only when equal apart from spacing.
    pub fn similarity(&self, o: &Key) -> f32 {
        if self.compact == o.compact { return 1.0; }
        let (a, b) = (self.squeezed.len(), o.squeezed.len());
        if a == 0 || b == 0 || a > b * 2 || b > a * 2 { return 0.0; }
        // The best this pair could reach. Callers ignore anything below 0.6, and this skips most of the work.
        let dice = dice(&self.grams, &o.grams);
        if 0.5 * a.min(b) as f32 / a.max(b) as f32 + 0.25 * dice + 0.33 < 0.6 { return 0.0; }
        let s = 0.5 * closeness(&self.squeezed, &o.squeezed) + 0.25 * dice + 0.25 * closeness(&self.sound, &o.sound);
        let same = self.same_sound(o);
        if same && self.sound.len() >= 3 { return (s + 0.08).min(0.97); }
        // One wrong letter in "word" is a different word; in "photoshop" it is a typo.
        let short = if !same && a.min(b) <= 4 { 0.08 } else { 0.0 };
        // Recognisers rarely get the first sound wrong.
        let first = if self.sound.first() == o.sound.first() { 0.0 } else { 0.12 };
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
    let (mut before, mut prev) = (Vec::new(), (0..=b.len()).collect::<Vec<usize>>());
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            row[j] = (prev[j] + 1).min(row[j - 1] + 1).min(prev[j - 1] + (a[i - 1] != b[j - 1]) as usize);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                let swap: &Vec<usize> = &before;
                row[j] = row[j].min(swap[j - 2] + 1);
            }
        }
        before = std::mem::replace(&mut prev, row);
    }
    1.0 - prev[b.len()] as f32 / a.len().max(b.len()).max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(Key::new("flip pee").same_sound(&Key::new("Flipi")) && !Key::new("flip").same_sound(&Key::new("Flipi")));
    }

    #[test]
    fn tokens() {
        assert_eq!(norm("o-open 50% Notepad++, please!"), "open 50 percent notepad plus plus please");
        assert_eq!(norm("What's github.com?"), "whats github.com");
    }
}
