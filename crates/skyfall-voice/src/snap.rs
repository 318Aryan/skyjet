//! Two claps or finger snaps in a row, found by loudness alone: no speech model runs and no sound is kept.
use std::collections::VecDeque;

/// 4 ms.
const BLOCK: usize = 64;
/// Blocks between the two: 220 to 640 ms. A double click of the mouse is faster.
const APART: std::ops::RangeInclusive<usize> = 55..=160;
/// Quiet needed before the first and after the second, so that applause, typing and hammering do not count.
const ALONE: usize = 90;
/// A sharp sound jumps up within a few blocks, wherever they happen to be cut, and is mostly gone after 80 ms.
const GONE: usize = 20;
/// Quietest sound that counts.
const LOUD: f32 = 0.03;
/// Change from sample to sample against loudness. Knocks, steps and voices are dull and stay far below.
const SHARP: f32 = 0.45;

#[derive(Default)]
pub struct Snaps { rest: Vec<f32>, last: f32, /** Loudness and sharpness of the newest blocks. */ blocks: VecDeque<(f32, f32)> }

impl Snaps {
    /// True once, a third of a second after the second sound.
    pub fn hear(&mut self, pcm: &[f32]) -> bool {
        self.rest.extend_from_slice(pcm);
        let mut found = false;
        for b in self.rest.as_chunks::<BLOCK>().0 {
            let (mut loud, mut change) = (0.0, 0.0);
            for v in b { loud += v * v; change += (v - self.last).powi(2); self.last = *v; }
            self.blocks.push_back(((loud / BLOCK as f32).sqrt(), (change / loud.max(1e-9)).sqrt()));
            if self.blocks.len() > 2 * ALONE + APART.end() { self.blocks.pop_front(); }
            if self.pair() { self.blocks.clear(); found = true; }
        }
        self.rest.drain(..self.rest.len() / BLOCK * BLOCK);
        found
    }

    /// Whether the second of two lonely sharp sounds began exactly `ALONE` blocks ago.
    fn pair(&self) -> bool {
        let Some(second) = self.blocks.len().checked_sub(ALONE) else { return false };
        let Some(b) = self.sharp(second) else { return false };
        APART.filter_map(|gap| second.checked_sub(gap)).any(|first| {
            let Some(a) = self.sharp(first) else { return false };
            let quiet = |from: usize, to: usize| self.blocks.range(from..to).all(|x| x.0 < a.min(b) * 0.4);
            first >= ALONE && a.max(b) < a.min(b) * 4.0 && quiet(first - ALONE, first - 1) && quiet(first + GONE, second - 1) && quiet(second + GONE, self.blocks.len())
        })
    }

    /// How loud the sharp sound is that begins at this block, if one does.
    fn sharp(&self, at: usize) -> Option<f32> {
        if at < 3 || at + GONE > self.blocks.len() { return None }
        let (peak, sharp) = (at..at + 4).map(|i| self.blocks[i]).max_by(|a, b| a.0.total_cmp(&b.0))?;
        (peak > LOUD && sharp > SHARP && self.blocks[at].0 > peak * 0.3 && self.blocks.range(at - 3..at - 1).all(|x| x.0 < peak * 0.25)).then_some(peak)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Faint noise with a fading burst at each time (ms); `dull` makes it a knock.
    fn sound(ms: usize, at: &[usize], fade_ms: f32, dull: bool) -> Vec<f32> {
        let mut seed = 7u32;
        let mut noise = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed as f32 / u32::MAX as f32 * 2.0 - 1.0 };
        let mut pcm: Vec<f32> = (0..ms * 16).map(|_| noise() * 0.002).collect();
        for t in at {
            for (i, v) in pcm[t * 16..].iter_mut().enumerate().take(16 * 400) {
                *v += 0.5 * (-(i as f32) / (16.0 * fade_ms)).exp() * if dull { (i as f32 * 0.08).sin() } else { noise() };
            }
        }
        pcm
    }
    fn times(pcm: &[f32]) -> usize { let mut s = Snaps::default(); pcm.chunks(160).filter(|c| s.hear(c)).count() }

    #[test]
    fn two_claps_count_and_other_sounds_do_not() {
        assert_eq!(times(&sound(2500, &[800, 1200], 12.0, false)), 1);
        assert_eq!(times(&sound(2500, &[800, 1030], 12.0, false)), 1, "quick ones");
        for (what, at, fade, dull) in [
            ("one clap", &[800][..], 12.0, false), ("a double click", &[800, 930], 3.0, false), ("too slow", &[800, 1700], 12.0, false),
            ("applause", &[800, 1100, 1400, 1700], 12.0, false), ("knocks", &[800, 1200], 12.0, true), ("long noises", &[800, 1200], 200.0, false),
        ] { assert_eq!(times(&sound(2600, at, fade, dull)), 0, "{what}"); }
    }

    /// Needs the downloaded recordings. Prints which ones would wake Skyfall.
    #[test]
    #[ignore]
    fn on_real_recordings() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/audio");
        for d in ["clap", "esc50", "ami", "commands", "arctic", "hinglish", "synthetic"] {
            let (mut files, mut hits, mut seconds) = (0, vec![], 0.0);
            for f in std::fs::read_dir(root.join(d)).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")) {
                let Ok(pcm) = crate::asr::read_wav(&f) else { continue };
                files += 1;
                seconds += pcm.len() as f32 / 16e3;
                // Quiet around the clip, as the rule asks for it.
                let pcm = [vec![0.0; 16 * 500], pcm, vec![0.0; 16 * 500]].concat();
                if times(&pcm) > 0 { hits.push(f.file_name().unwrap().to_string_lossy().into_owned()) }
            }
            println!("{d}: {} of {files} files, {seconds:.0} s {hits:?}", hits.len());
        }
        // Single claps cut out of the applause, played twice.
        let (mut single, mut found) = (0, [[0; 4]; 3]);
        for f in std::fs::read_dir(root.join("clap")).into_iter().flatten().flatten() {
            let Ok(pcm) = crate::asr::read_wav(&f.path()) else { continue };
            let level: Vec<f32> = pcm.as_chunks::<BLOCK>().0.iter().map(|b| crate::echo::rms(b)).collect();
            let alone = |i: &usize| level[i - 25..*i - 1].iter().chain(&level[i + 35..i + 45]).all(|l| *l < level[*i] * 0.3);
            let Some(i) = (25..level.len().saturating_sub(45)).filter(|i| level[*i] > 0.03 && level[i - 25..i + 45].iter().all(|l| *l <= level[*i])).find(alone) else { continue };
            single += 1;
            let clap = &pcm[(i - 3) * BLOCK..(i + 42) * BLOCK];
            for (row, gain) in [1.0, 0.5, 0.25].into_iter().enumerate() {
                for (col, gap) in [250, 350, 450, 600].into_iter().enumerate() {
                    let mut pcm = sound(2500, &[], 1.0, false);
                    for at in [800, 800 + gap] { for (v, c) in pcm[at * 16..].iter_mut().zip(clap) { *v += c * gain / level[i] * 0.2 } }
                    found[row][col] += times(&pcm);
                }
            }
        }
        println!("double claps found of {single}, loud to soft, 250 to 600 ms apart: {found:?}");
    }
}
