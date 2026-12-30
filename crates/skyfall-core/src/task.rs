use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    #[default]
    Idle, Listening, Interpreting, Preparing, Executing, Paused, AwaitingApproval, Recovering, Completed, Failed, Cancelled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Ask,
    Guide,
    /// Settings saved by an older version may still say "workflow".
    #[default]
    #[serde(alias = "workflow")]
    Execute,
}

impl Mode {
    /// Whether Skyfall does things itself.
    pub fn acts(self) -> bool { self == Mode::Execute }
}

impl TaskState {
    pub fn terminal(self) -> bool { matches!(self, Self::Completed | Self::Failed | Self::Cancelled) }

    pub fn can_become(self, next: Self) -> bool {
        use TaskState::*;
        if self == next { return false; }
        match self {
            Idle => matches!(next, Listening | Interpreting),
            Completed | Failed | Cancelled => matches!(next, Idle | Listening | Interpreting),
            // Any live state can be cancelled or fail.
            _ if matches!(next, Cancelled | Failed) => true,
            Listening => matches!(next, Interpreting | Idle),
            Interpreting => matches!(next, Preparing | Executing | AwaitingApproval | Paused | Completed | Idle),
            Preparing => matches!(next, Executing | AwaitingApproval | Paused | Completed),
            Executing => matches!(next, Paused | AwaitingApproval | Recovering | Completed),
            Paused => matches!(next, Interpreting | Preparing | Executing | AwaitingApproval | Recovering),
            AwaitingApproval => matches!(next, Executing | Preparing | Paused),
            Recovering => matches!(next, Executing | Paused | AwaitingApproval | Completed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TaskState::*;
    #[test]
    fn transitions() {
        assert!(Executing.can_become(Paused) && Paused.can_become(Executing));
        assert!(AwaitingApproval.can_become(Cancelled));
        assert!(!Cancelled.can_become(Executing), "a cancelled task must never resume");
        assert!(!Idle.can_become(Executing));
    }
}
