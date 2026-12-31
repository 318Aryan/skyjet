//! The one switch every action passes through. Lock-free, so the emergency-stop
//! thread can close it even while everything else is stuck.
use std::sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering::SeqCst}};
use std::time::Duration;

#[derive(Default, Debug)]
pub struct Gate { epoch: AtomicU64, paused: AtomicBool, takeovers: AtomicU64 }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Halt { Cancelled, TakenOver }

impl std::fmt::Display for Halt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(match self { Self::Cancelled => "cancelled", Self::TakenOver => "the person used the mouse or keyboard just now, so this step was not finished; see what is there now, then do the same step again if it is still needed" }) }
}
impl std::error::Error for Halt {}

/// Permission to act, valid until the next `cancel_all`.
#[derive(Clone, Debug)]
pub struct Permit { gate: Arc<Gate>, epoch: u64, /** Ends with the next takeover instead of going on after it. */ hands: Option<u64> }

impl Gate {
    pub fn new() -> Arc<Self> { Arc::default() }
    pub fn permit(self: &Arc<Self>) -> Permit { Permit { gate: self.clone(), epoch: self.epoch.load(SeqCst), hands: None } }
    /// Invalidates every outstanding permit and lifts any pause.
    pub fn cancel_all(&self) {
        self.epoch.fetch_add(1, SeqCst);
        self.paused.store(false, SeqCst);
    }
    pub fn set_paused(&self, on: bool) { self.paused.store(on, SeqCst); }
    /// The user took the mouse or keyboard: pauses, and tells a half-finished action not to continue blindly.
    pub fn take_over(&self) { self.takeovers.fetch_add(1, SeqCst); self.set_paused(true); }
    pub fn is_paused(&self) -> bool { self.paused.load(SeqCst) }
}

impl Permit {
    pub fn cancelled(&self) -> bool { self.gate.epoch.load(SeqCst) != self.epoch }
    pub fn takeovers(&self) -> u64 { self.gate.takeovers.load(SeqCst) }
    /// For one step judged when `takeovers` was `seen`: what it was judged on may be gone after a takeover.
    pub fn until_takeover(&self, seen: u64) -> Self { Self { hands: Some(seen), ..self.clone() } }
    /// Like `check`, but a pause does not hold it: for the moment between pressing a key or button and letting go of it.
    pub fn alive(&self) -> Result<(), Halt> {
        if self.cancelled() { return Err(Halt::Cancelled); }
        if self.hands.is_some_and(|h| h != self.takeovers()) { return Err(Halt::TakenOver); }
        Ok(())
    }
    /// Blocks while paused; errors once cancelled.
    pub fn check(&self) -> Result<(), Halt> {
        loop {
            self.alive()?;
            if !self.gate.is_paused() { return Ok(()); }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_kills_old_permits_only() {
        let g = Gate::new();
        let old = g.permit();
        assert!(old.check().is_ok());
        g.cancel_all();
        assert_eq!(old.check(), Err(Halt::Cancelled));
        assert!(g.permit().check().is_ok());
    }

    #[test]
    fn a_step_does_not_go_on_after_a_takeover() {
        let g = Gate::new();
        let (task, step) = (g.permit(), g.permit().until_takeover(g.permit().takeovers()));
        assert!(step.check().is_ok());
        g.take_over();
        assert_eq!(step.check(), Err(Halt::TakenOver));
        g.set_paused(false);
        assert_eq!(step.check(), Err(Halt::TakenOver));
        assert!(task.check().is_ok());
    }

    #[test]
    fn pause_blocks_and_cancel_wakes_a_paused_action() {
        let g = Gate::new();
        let p = g.permit();
        g.set_paused(true);
        let t = std::thread::spawn(move || p.check());
        std::thread::sleep(Duration::from_millis(30));
        assert!(!t.is_finished());
        assert!(g.permit().alive().is_ok(), "a key that is down may still come up");
        g.cancel_all();
        assert_eq!(t.join().unwrap(), Err(Halt::Cancelled));
    }
}
