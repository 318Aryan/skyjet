use crate::Action;
use serde::{Deserialize, Serialize};

/// What Tier 1/2 made of some words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Resolution {
    Act {
        /// Usually one; "open notepad and turn the volume down" gives two.
        actions: Vec<Action>,
        confidence: f32,
        /// Short past-tense-free label for the timeline, e.g. "Open Gmail".
        label: String,
        /// Safe to run before the sentence ends: harmless, reversible, and the words so far
        /// cannot plausibly continue into something different.
        early: bool,
    },
    Control { control: Control },
    /// The intent is clear but one detail is not.
    Clarify { question: String, options: Vec<String> },
    /// Needs Claude. `text` is the corrected instruction.
    Escalate { text: String },
    RunWorkflow { name: String },
    /// Filler, silence artefacts, or an unfinished phrase.
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Control { Stop, Pause, Resume, Approve, Deny, StopListening, /** What was just done was wrong: it is noted down on this PC. */ Wrong, Mode(crate::Mode) }
