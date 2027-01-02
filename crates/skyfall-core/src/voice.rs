use serde::{Deserialize, Serialize};

/// What the voice engine tells the runtime. `utterance` increases by one per spoken utterance.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VoiceEvent {
    Ready,
    /// Neural VAD opened. Not yet proof that the user is talking to us.
    SpeechStart { utterance: u64 },
    /// Streaming hypothesis. `audio_lag_ms` = now minus capture time of the newest sample decoded.
    /// `paused`: the voice has stopped for a moment, so the last word is complete.
    Partial { utterance: u64, text: String, audio_lag_ms: f32, paused: bool },
    /// What a listening service understood, usually before the Final of the same utterance. `actions` are quick ones, `ask` is
    /// a bigger request in the user's words. Both empty: it was not meant for the computer. Without this event the Final counts.
    Request { utterance: u64, actions: Vec<Wish>, ask: Option<String>, heard: String, since_speech_end_ms: f32 },
    /// Real user speech passed every barge-in test while Skyjet was busy.
    Interruption { utterance: u64, latency_ms: f32 },
    Final { utterance: u64, text: String, confidence: f32, alternatives: Vec<String>, since_speech_end_ms: f32, secondary: bool },
    /// Sound that was judged not to be a command (noise, echo, other speaker).
    Rejected { utterance: u64, reason: String },
    /// 0..1 microphone level for the waveform, about 30 per second.
    Level { rms: f32 },
    Error { message: String },
    /// Two claps or finger snaps while not listening.
    Snap,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceConfig {
    pub model_dir: String,
    /// Endpoint id; `None` follows the Windows default.
    pub input_device: Option<String>,
    /// 0 = hard to interrupt, 1 = interrupts eagerly.
    pub sensitivity: f32,
    pub secondary_enabled: bool,
    /// Only accept the enrolled speaker. Without this a voice profile shuts out nobody but clear strangers.
    pub verify_speaker: bool,
    /// Keeps the microphone open while not listening, only to notice two claps or finger snaps.
    pub snap: bool,
    /// What the user speaks besides English, such as "es"; "en" for English only.
    pub language: String,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self { model_dir: String::new(), input_device: None, sensitivity: 0.5, secondary_enabled: true, verify_speaker: false, snap: false, language: "hi".into() }
    }
}

impl VoiceConfig {
    /// The second speech model for the language, and the detector it needs, by their names in scripts/models.json.
    /// `None` where it brought no more commands right than the first model alone: see BENCHMARKS.md.
    pub fn second_files(&self) -> Option<[&'static str; 2]> {
        let model = match self.language.as_str() {
            "en" | "hi" => "hindi.tzf",
            "it" => "italian.tzf",
            "fr" => "french.tzf",
            "pl" => "polish.tzf",
            "ru" | "uk" => "russian_ukrainian.tzf",
            _ => return None,
        };
        Some([model, "second_vad.onnx"])
    }
}

/// A quick action by name, such as `open_app`, and what it is about; empty when there is nothing to say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wish { pub action: String, pub target: String }
