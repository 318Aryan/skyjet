//! Microphone, speech recognition and barge-in. Everything runs locally; no audio is written to disk.
pub mod asr;
mod audio;
#[doc(hidden)]
pub mod cloud;
mod echo;
mod engine;
mod snap;
pub mod speaker;
mod turn;

pub use audio::{InputDevice, input_devices};
pub use cloud::CloudStatus;
pub use engine::{UNCERTAIN, VoiceEngine};

pub const MODEL_NAME: &str = "Parakeet TDT 0.6B v3";
