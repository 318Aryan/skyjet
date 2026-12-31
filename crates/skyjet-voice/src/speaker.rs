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

fn profile_in(app: &str) -> Result<PathBuf> { Ok(PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?).join(app).join("voice_profile.json")) }
/// Under Skyjet's old name, which is only read and deleted.
const OLD: &str = "Skyfall";

pub fn load_profile() -> Option<Vec<f32>> { load(&profile_in("Skyjet").ok()?, &profile_in(OLD).ok()?) }
fn load(new: &Path, old: &Path) -> Option<Vec<f32>> { serde_json::from_slice(&std::fs::read(new).or_else(|_| std::fs::read(old)).ok()?).ok() }
pub fn save_profile(e: &[f32]) -> Result<()> {
    let p = profile_in("Skyjet")?;
    std::fs::create_dir_all(p.parent().unwrap())?;
    Ok(std::fs::write(p, serde_json::to_vec(e)?)?)
}
pub fn delete_profile() -> Result<()> {
    // The old one first, or it would come back.
    for app in [OLD, "Skyjet"] {
        if let Err(e) = std::fs::remove_file(profile_in(app)?) && e.kind() != std::io::ErrorKind::NotFound { return Err(e.into()); }
    }
    Ok(())
}

#[test]
fn a_profile_under_the_old_name_is_used_until_there_is_a_new_one() {
    let d = std::env::temp_dir().join(format!("skyjet-profile-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let (new, old) = (d.join("new.json"), d.join("old.json"));
    assert!(load(&new, &old).is_none());
    std::fs::write(&old, "[1.0]").unwrap();
    assert_eq!(load(&new, &old), Some(vec![1.0]));
    std::fs::write(&new, "[2.0]").unwrap();
    assert_eq!(load(&new, &old), Some(vec![2.0]));
    std::fs::remove_dir_all(&d).unwrap();
}
