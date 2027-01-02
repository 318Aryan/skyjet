//! Speaker check. Only an embedding is ever stored, in the user's local application data.
use anyhow::{Context, Result};
use sherpa_onnx::{SpeakerEmbeddingExtractor, SpeakerEmbeddingExtractorConfig};
use std::path::{Path, PathBuf};

pub struct Speaker(SpeakerEmbeddingExtractor);

impl Speaker {
    pub fn load(model: &Path) -> Result<Self> {
        SpeakerEmbeddingExtractor::create(&SpeakerEmbeddingExtractorConfig { model: Some(model.to_string_lossy().into_owned()), num_threads: 2, debug: false, provider: Some(crate::asr::provider()) })
            .map(Self).context("could not load the speaker model")
    }
    /// Unit-length embedding; `None` when there is too little audio.
    pub fn embed(&self, pcm: &[f32]) -> Option<Vec<f32>> {
        let s = self.0.create_stream()?;
        s.accept_waveform(crate::asr::RATE, pcm);
        s.input_finished();
        if !self.0.is_ready(&s) { return None }
        let mut e = self.0.compute(&s)?;
        let n = e.iter().map(|v| v * v).sum::<f32>().sqrt();
        if n == 0.0 || n.is_nan() { return None }
        e.iter_mut().for_each(|v| *v /= n);
        Some(e)
    }
}

/// Cosine of two unit vectors; -1 when they come from different models.
pub fn similarity(a: &[f32], b: &[f32]) -> f32 { if a.len() == b.len() { a.iter().zip(b).map(|(x, y)| x * y).sum() } else { -1.0 } }

/// One voice out of several recordings of it, without those that sound like somebody else. `None` when fewer than half are left, or under four.
pub fn average(voices: &[Vec<f32>], same: f32) -> Option<Vec<f32>> {
    let mean = |v: &[&Vec<f32>]| {
        let mut m: Vec<f32> = (0..v.first()?.len()).map(|i| v.iter().map(|e| e[i]).sum()).collect();
        let n = m.iter().map(|x| x * x).sum::<f32>().sqrt();
        m.iter_mut().for_each(|x| *x /= n);
        (n > 0.0).then_some(m)
    };
    let all = mean(&voices.iter().collect::<Vec<_>>())?;
    let near: Vec<_> = voices.iter().filter(|v| similarity(&all, v) >= same).collect();
    if near.len() < 4 || near.len() * 2 < voices.len() { return None }
    mean(&near)
}

#[cfg(target_os = "macos")]
fn profile_path() -> Result<PathBuf> { Ok(PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?).join("Library/Application Support/Skyfall/voice_profile.json")) }
#[cfg(windows)]
fn profile_path() -> Result<PathBuf> { Ok(PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?).join("Skyfall").join("voice_profile.json")) }

pub fn load_profile() -> Option<Vec<f32>> { serde_json::from_slice(&std::fs::read(profile_path().ok()?).ok()?).ok() }
pub fn save_profile(e: &[f32]) -> Result<()> {
    let p = profile_path()?;
    std::fs::create_dir_all(p.parent().unwrap())?;
    Ok(std::fs::write(p, serde_json::to_vec(e)?)?)
}
pub fn delete_profile() -> Result<()> {
    match std::fs::remove_file(profile_path()?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_profile_is_one_voice() {
        let (me, other) = (vec![1.0, 0.0], vec![0.0, 1.0]);
        let v = vec![me.clone(), vec![0.8, 0.6], me.clone(), vec![0.8, -0.6], other.clone()];
        let p = average(&v, 0.45).unwrap();
        assert!(similarity(&p, &me) > 0.99, "the stranger is left out: {p:?}");
        assert!(average(&v[..3], 0.45).is_none(), "too few");
        let crowd: Vec<Vec<f32>> = (0..8).map(|i| (0..8).map(|j| f32::from(u8::from(i == j))).collect()).collect();
        assert!(average(&crowd, 0.45).is_none() && average(&[], 0.45).is_none());
    }
}
