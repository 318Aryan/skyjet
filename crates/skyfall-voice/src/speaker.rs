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
