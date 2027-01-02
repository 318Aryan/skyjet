//! Microphone, speech recognition and barge-in. Everything runs locally; no audio is written to disk.
pub mod asr;
mod audio;
mod cloud;
mod echo;
mod engine;
mod snap;
pub mod speaker;
mod turn;

pub use audio::{InputDevice, input_devices};
pub use cloud::{CloudStatus, News, Order};
pub use engine::{SECOND_CONFIDENCE, UNCERTAIN, VoiceEngine};

/// The second model in the model folder.
pub const SECOND_FILES: [&str; 2] = asr::Hindi::FILES;
pub const MODEL_NAME: &str = "Parakeet TDT 0.6B v3";
