//! Types and rules shared by every Skyjet component. No OS calls live here.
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

/// The data folder from when Skyjet was called Skyfall. None for a test or portable copy.
pub fn old_data(data: &std::path::Path) -> Option<std::path::PathBuf> {
    data.ends_with("app.skyjet.desktop").then(|| data.with_file_name("app.skyfall.desktop")).filter(|o| o.is_dir())
}

/// What a mutex guards stays usable after another thread panicked.
pub fn lock<T: ?Sized>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> { m.lock().unwrap_or_else(std::sync::PoisonError::into_inner) }
