//! Microphone, speech recognition, barge-in and speech output. Everything runs locally; no audio is written to disk.
pub mod asr;
mod audio;
mod echo;
mod engine;
pub mod speaker;
mod tts;
mod turn;

pub use audio::{InputDevice, input_devices};
pub use engine::{UNCERTAIN, VoiceEngine};

pub const MODEL_NAME: &str = "Parakeet TDT 0.6B v3";
