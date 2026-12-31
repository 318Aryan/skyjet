//! Tells sound that leaks from the speakers apart from a person in the room, by comparing loudness curves.
use std::{collections::VecDeque, time::{Duration, Instant}};

/// Loudness of one 32 ms frame that ended at the given time.
pub type Level = (Instant, f32);
const FRAME: Duration = Duration::from_millis(32);
const QUIET: f32 = 1e-3;

pub fn rms(x: &[f32]) -> f32 { (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt() }

/// Highest correlation between microphone and speaker loudness over delays of 0 to 320 ms. 0 when the speakers were
/// mostly silent or there is too little sound to judge.
pub fn follows(mic: &[Level], speakers: &VecDeque<Level>) -> f32 {
    if mic.len() < 12 || speakers.is_empty() { return 0.0 }
    let db = |v: f32| v.max(1e-5).log10();
    (0..=10).map(|lag| {
        let mut pairs = Vec::with_capacity(mic.len());
        let mut loud = 0;
        for (t, m) in mic {
            let Some(at) = t.checked_sub(FRAME * lag) else { continue };
            let i = speakers.partition_point(|(s, _)| *s < at);
            // WASAPI sends nothing while nothing plays, so a gap means silence.
            let s = speakers.get(i).filter(|(s, _)| *s - at < FRAME).map_or(0.0, |(_, v)| *v);
            loud += (s > QUIET) as usize;
            pairs.push((db(*m), db(s.max(QUIET / 10.0))));
        }
        if loud * 2 < mic.len() { 0.0 } else { correlation(&pairs) }
    }).fold(0.0, f32::max)
}

fn correlation(p: &[(f32, f32)]) -> f32 {
    let n = p.len() as f32;
    let (mx, my) = (p.iter().map(|v| v.0).sum::<f32>() / n, p.iter().map(|v| v.1).sum::<f32>() / n);
    let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
    for (x, y) in p { xy += (x - mx) * (y - my); xx += (x - mx).powi(2); yy += (y - my).powi(2) }
    if xx * yy > 0.0 { xy / (xx * yy).sqrt() } else { 0.0 }
}
