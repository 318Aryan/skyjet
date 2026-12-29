//! The message contract between the Rust runtime and the React frontend. `ui/src/ipc.ts` mirrors it.
use crate::{Mode, Rect, TaskState, VoiceConfig};
use serde::{Deserialize, Serialize};

/// Emitted on the single Tauri event channel `skyfall`.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    State { state: TaskState, task: Option<String>, listening: bool },
    Partial { text: String },
    /// `role` is `user`, `assistant` or `notice`. `delta` appends to the message with the same id.
    Message { id: u64, role: &'static str, text: String, delta: bool },
    /// Same `id` again means the step changed status.
    Step { id: u64, label: String, status: StepStatus, detail: Option<String>, ms: Option<f64>, tier: u8 },
    /// `at`: the button that sends, where Tab is offered.
    Approval { id: u64, reason: String, detail: String, at: Option<Rect>, /** Goes ahead by itself after this many seconds without a no. */ seconds: Option<u32> },
    ApprovalClosed { id: u64 },
    Clarify { question: String, options: Vec<String> },
    Level { rms: f32 },
    /// Replaces the overlay's contents. Empty clears it. Physical virtual-desktop pixels.
    Overlay { marks: Vec<Mark> },
    /// Where the AI is about to act, for the pointer drawn on the overlay. `to` is the end of a drag. Physical virtual-desktop pixels.
    Pointer { x: i32, y: i32, to: Option<(i32, i32)>, press: bool },
    /// Ends the moment in which the overlay has moved in on a mark. The marks stay.
    Settle,
    Settings { settings: Box<Settings> },
    /// The screen is being recorded for this many more seconds; 0 when it ends.
    Recording { seconds: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus { Running, Done, Unverified, Failed, Denied, Cancelled }

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Mark {
    pub rect: Rect,
    /// `box` (the view moves in on it for a moment), `arrow` (points at the rect), `note` (a panel with `label`, on the monitor that `rect` covers) or `path`.
    pub shape: String,
    pub label: Option<String>,
    /// One of `COLORS`; `None` is the usual look.
    pub color: Option<String>,
    /// Drawn for `path`, whose `rect` is the space it takes. Ends where it began: closed. One point: only the label, there.
    #[serde(default)]
    pub path: Vec<(i32, i32)>,
    /// `thin` or `thick`; anything else is normal.
    #[serde(default)]
    pub width: Option<String>,
}
pub const COLORS: [&str; 7] = ["red", "orange", "yellow", "green", "blue", "white", "black"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub mode: Mode,
    /// Claude model id.
    pub model: String,
    /// OpenAI model id. Empty means the one Codex recommends.
    pub openai_model: String,
    /// On a plan: `claude_code`, `chatgpt`. Billed by use: `api` (Anthropic), `openai_api`. Keys live in Windows Credential Manager.
    pub provider: String,
    /// Go on with credits the user bought once a plan's allowance is used up.
    pub paid_extra: bool,
    pub shortcut: String,
    pub stop_shortcut: String,
    pub listen_shortcut: String,
    /// `toggle` (press to start, press to stop) or `hold` (listen while the keys are down).
    pub listen_mode: String,
    pub voice_enabled: bool,
    pub screen_capture: bool,
    /// The AI may take a still picture with the camera. Off unless the user switches it on.
    pub camera: bool,
    /// A second, small AI compares doubtful steps of the AI with what the user said.
    pub second_look: bool,
    /// The user gave their yes to everything in advance: no step of a task waits for approval. What the rules refuse stays refused.
    pub allow_all: bool,
    /// Sending words and other steps that are not grave go ahead by themselves after a few seconds without a no.
    pub countdown: bool,
    /// Was `listen_on_open`, on by default at first and saved that way: under a new name such installs stop listening by themselves.
    pub listen_when_shown: bool,
    /// Shows a text box in the bar.
    pub typing: bool,
    /// Shows the words as they are heard.
    pub captions: bool,
    /// What the user always wants of the AI, in their own words.
    pub instructions: String,
    /// `fast`, or `careful`: the AI shows where it is going a moment before it acts.
    pub pace: String,
    /// `start`: the name of an app is typed into the Start menu for all to see. `direct`: the app just opens, which is faster.
    pub open_apps: String,
    /// Speech goes to Google Gemini to be understood, with the user's own key. Off unless they switch it on.
    pub cloud_listening: bool,
    /// Dollars a day it may cost at paid prices, 0 for no limit; after that speech stays on this PC.
    pub cloud_limit: f64,
    pub voice: VoiceConfig,
    pub blocked_apps: Vec<String>,
    /// Blacked out of every screenshot.
    pub private_apps: Vec<String>,
    /// The first-launch setup has been finished or skipped.
    pub onboarded: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let private = ["1password", "bitwarden", "keepass", "keepassxc", "lastpass", "dashlane", "protonpass"].map(String::from).to_vec();
        Self {
            theme: "system".into(), mode: Mode::Execute, model: "claude-haiku-5-5".into(), openai_model: String::new(), provider: "api".into(), paid_extra: false,
            shortcut: "Ctrl+Alt+Space".into(), stop_shortcut: "Ctrl+Alt+Backspace".into(), listen_shortcut: "Ctrl+Alt+S".into(), listen_mode: "toggle".into(),
            voice_enabled: true, screen_capture: true, camera: false, second_look: true, allow_all: false, countdown: false, listen_when_shown: false, typing: false, captions: false, instructions: String::new(), pace: "fast".into(), open_apps: "start".into(), cloud_listening: false, cloud_limit: 0.5,
            voice: VoiceConfig::default(), blocked_apps: private.clone(), private_apps: private, onboarded: false,
        }
    }
}
