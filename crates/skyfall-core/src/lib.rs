//! Types and rules shared by every Skyfall component. No OS calls live here.
pub mod action;
pub mod desktop;
pub mod gate;
pub mod intent;
pub mod metrics;
pub mod policy;
pub mod task;
pub mod ui;
pub mod voice;

pub use action::*;
pub use desktop::*;
pub use intent::{Control, Resolution};
pub use policy::{Origin, Permissions, Target, Verdict, app_key, clean_path, judge, key_name, listed};
pub use task::{Mode, TaskState};
pub use voice::{VoiceConfig, VoiceEvent};
pub use gate::{Gate, Halt, Permit};
