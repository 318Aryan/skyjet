use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use skyfall_core::Action;

pub const KINDS: [&str; 8] = ["alias", "website", "vocabulary", "preference", "correction", "workflow", "rule", "route"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item { pub id: i64, pub key: String, pub value: String }

/// Everything the resolver needs from memory.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemorySnapshot {
    /// Spoken phrase -> an app, a site or a whole command.
    pub aliases: Vec<(String, String)>,
    /// Spoken name -> http(s) address.
    pub websites: Vec<(String, String)>,
    /// Words the recogniser should be corrected towards, e.g. "Flipi".
    pub vocabulary: Vec<String>,
    pub preferences: Vec<(String, String)>,
    /// Misheard phrase -> meant phrase.
    pub corrections: Vec<(String, String)>,
    pub workflows: Vec<(String, Vec<Action>)>,
}

impl MemorySnapshot {
    /// Words the recogniser should be biased towards.
    pub fn vocabulary_words(&self) -> Vec<String> { self.vocabulary.clone() }
}

pub fn is_web_url(url: &str) -> bool {
    let l = url.trim().to_lowercase();
    l.strip_prefix("https://").or_else(|| l.strip_prefix("http://"))
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_alphanumeric()) && !rest.contains(char::is_whitespace))
}

pub fn parse_workflow(json: &str) -> Result<Vec<Action>> {
    let actions: Vec<Action> = serde_json::from_str(json).map_err(|e| anyhow::anyhow!("not a valid workflow: {e}"))?;
    ensure!(!actions.is_empty(), "a workflow needs at least one step");
    for a in &actions {
        match a {
            Action::OpenUrl { url } if !is_web_url(url) => bail!("only http and https links can be saved in a workflow"),
            // Window handles and element ids are reused by Windows, so a saved one could hit something else later.
            Action::FocusWindow { .. } | Action::Window { hwnd: Some(_), .. } | Action::InvokeElement { .. } | Action::SetElementText { .. } =>
                bail!("a workflow cannot refer to one particular open window"),
            Action::Hotkey { keys } if keys.is_empty() => bail!("a shortcut step has no keys"),
            _ => {}
        }
    }
    Ok(actions)
}

/// Checks and normalises an item before it is saved.
pub fn validate(kind: &str, key: &str, value: &str) -> Result<(String, String)> {
    let (key, value) = (key.trim(), value.trim());
    ensure!(KINDS.contains(&kind), "unknown memory kind {kind}");
    ensure!(!key.is_empty(), "the name is empty");
    ensure!(key.chars().count() <= 200, "the name is too long");
    match kind {
        "website" => ensure!(is_web_url(value), "a website must start with http:// or https://"),
        "workflow" => { parse_workflow(value)?; }
        "alias" | "correction" | "preference" | "rule" | "route" => ensure!(!value.is_empty(), "the value is empty"),
        _ => {}
    }
    Ok((key.into(), value.into()))
}
