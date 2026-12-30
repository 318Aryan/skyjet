//! Types and rules shared by every Skyfall component. No OS calls live here.
pub mod action;
pub mod desktop;
pub mod gate;
pub mod guard;
pub mod intent;
pub mod metrics;
pub mod policy;
pub mod task;
pub mod ui;
pub mod voice;

pub use action::*;
pub use desktop::*;
pub use intent::{Control, Resolution};
pub use policy::{Origin, Permissions, Target, Verdict, address_bar, app_key, clean_path, judge, key_name, listed, may_go_ahead, second_look, sends};
pub use task::{Mode, TaskState};
pub use voice::{VoiceConfig, VoiceEvent, Wish};
pub use gate::{Gate, Halt, Permit};

/// Ends the value of a page that has more below.
pub const MORE_BELOW: &str = " (continues below the visible part; scroll to read it)";
