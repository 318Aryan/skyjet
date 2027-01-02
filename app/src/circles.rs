//! Notices when the AI goes in circles, in any app. It costs no AI call, because it only compares steps with what came of them.
use skyfall_core::Action;

#[derive(Default)]
pub struct Circles { dead: Vec<String>, way: i32, turns: u32, scrolls: u32 }

impl Circles {
    /// Takes what was just done and whether anything changed. The answer is what to tell the AI, if anything.
    pub fn note(&mut self, actions: &[Action], changed: bool) -> Option<&'static str> {
        let way = actions.iter().rev().find_map(|a| if let Action::Scroll { dy, .. } = a { Some(dy.signum()) } else { None }).unwrap_or(0);
        if way == 0 { (self.way, self.turns, self.scrolls) = (0, 0, 0); }
        else {
            if self.way == -way { self.turns += 1; }
            (self.way, self.scrolls) = (way, self.scrolls + 1);
            if self.turns >= 2 || self.scrolls >= 4 { return Some("You keep scrolling. Call read: it gives you the whole page at once, with find for what you look for."); }
        }
        // Other steps, such as a key for the next song, may well work without a visible change.
        if changed || !actions.iter().all(|a| matches!(a, Action::InvokeElement { .. } | Action::OpenUrl { .. })) { return None; }
        let step = format!("{actions:?}");
        let again = self.dead.contains(&step);
        self.dead.push(step);
        again.then_some("You did exactly this before, and nothing changed then either. Try another way, or tell the user in one sentence what stands in the way.")
    }
}

/// The parts of a long text that hold one of the words, each with the lines around it. Without words, all of it. At most `most` bytes at once; `part` counts from 1.
pub fn passages(text: &str, find: &str, most: usize, part: u64) -> String {
    // A page may come as one endless line.
    let pieces = |mut l| std::iter::from_fn(move || { let (a, b) = str::split_at(l, l.floor_char_boundary(most / 4 + 4)); l = b; (!a.is_empty()).then_some(a) });
    let lines: Vec<&str> = text.split(['\n', '\r']).flat_map(pieces).map(|l| l.trim_matches(|c: char| c.is_whitespace() || c == '\u{fffc}')).filter(|l| !l.is_empty()).collect();
    let words: Vec<String> = find.to_lowercase().split_whitespace().filter(|w| w.chars().count() > 2).map(Into::into).collect();
    let hits: Vec<bool> = lines.iter().map(|l| { let l = l.to_lowercase(); words.iter().any(|w| l.contains(w)) }).collect();
    let near = |n: usize| words.is_empty() || hits[n.saturating_sub(2)..(n + 3).min(hits.len())].contains(&true);
    let (mut out, mut gap, mut at) = (String::new(), false, 1);
    for (n, l) in lines.iter().enumerate() {
        if !near(n) { gap = true; continue; }
        if out.len() + l.len() > most {
            if at == part { out += &format!("(more follows; call read with part {}, or with find for what you need)\n", part + 1); break; }
            at += 1;
            out.clear();
        }
        if std::mem::take(&mut gap) { out += "...\n"; }
        out += l;
        out.push('\n');
    }
    if at < part { String::new() } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn going_in_circles_is_noticed_and_working_is_not() {
        let press = |element| [Action::InvokeElement { hwnd: 1, element }];
        let scroll = |dy| [Action::Scroll { x: 1, y: 1, dx: 0, dy }];
        let mut c = Circles::default();
        for _ in 0..9 { assert!(c.note(&press(1), true).is_none(), "next, next, next"); }
        assert!(c.note(&press(2), false).is_none() && c.note(&press(3), false).is_none());
        assert!(c.note(&press(2), false).unwrap().contains("exactly this"));
        assert!(c.note(&scroll(5), true).is_none() && c.note(&scroll(-5), true).is_none());
        assert!(c.note(&scroll(5), true).unwrap().contains("read"));
        c.note(&press(4), true);
        assert!((0..3).all(|_| c.note(&scroll(5), true).is_none()) && c.note(&scroll(5), true).is_some());
    }
    #[test]
    fn a_long_text_is_cut_to_what_is_looked_for() {
        let text = (0..100).map(|n| format!("line {n}")).chain(["Opening hours: 9 to 5".into()]).collect::<Vec<_>>().join("\n");
        assert_eq!(passages(&text, "opening", 999, 1), "...\nline 98\nline 99\nOpening hours: 9 to 5\n");
        assert!(passages(&text, "", 60, 1).starts_with("line 0\n") && passages(&text, "", 60, 1).contains("read with part 2") && passages("", "x", 9, 1).is_empty());
        // Part after part gives all of it, once, also of a page without line breaks.
        for long in [text.repeat(3), "नमस्ते दुनिया ".repeat(200)] {
            let parts: Vec<String> = (1..).map(|n| passages(&long, "", 500, n)).take_while(|p| !p.is_empty()).collect();
            let all: String = parts.iter().flat_map(|p| p.lines()).filter(|l| !l.starts_with("(more follows")).collect();
            assert!(parts.len() > 2 && parts.iter().all(|p| p.len() < 600), "{}", parts.len());
            assert_eq!(all.replace(' ', ""), long.replace(['\n', ' '], ""));
        }
    }
}
