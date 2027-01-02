//! Microphone, speech recognition and barge-in. Everything runs locally; no audio is written to disk.
pub mod asr;
#[cfg_attr(target_os = "macos", path = "audio_mac.rs")]
mod audio;
mod cloud;
mod echo;
mod engine;
mod snap;
#[cfg_attr(windows, path = "system_win.rs")]
#[cfg_attr(target_os = "macos", path = "system_mac.rs")]
mod system;
pub mod speaker;
mod turn;

pub use audio::{InputDevice, input_devices};
pub use cloud::{CloudStatus, News, Order};
pub use engine::{SECOND_CONFIDENCE, UNCERTAIN, VoiceEngine};

pub const MODEL_NAME: &str = "Parakeet TDT 0.6B v3";
