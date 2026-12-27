//! The one switch every action passes through. Lock-free, so the emergency-stop
//! thread can close it even while everything else is stuck.
use std::sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering::SeqCst}};
use std::time::Duration;

#[derive(Default, Debug)]
pub struct Gate { epoch: AtomicU64, paused: AtomicBool }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Halt { Cancelled }

impl std::fmt::Display for Halt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("cancelled") }
}
impl std::error::Error for Halt {}

/// Permission to act, valid until the next `cancel_all`.
#[derive(Clone, Debug)]
pub struct Permit { gate: Arc<Gate>, epoch: u64 }

impl Gate {
    pub fn new() -> Arc<Self> { Arc::default() }
    pub fn permit(self: &Arc<Self>) -> Permit { Permit { gate: self.clone(), epoch: self.epoch.load(SeqCst) } }
    /// Invalidates every outstanding permit and lifts any pause.
    pub fn cancel_all(&self) {
        self.epoch.fetch_add(1, SeqCst);
        self.paused.store(false, SeqCst);
    }
    pub fn set_paused(&self, on: bool) { self.paused.store(on, SeqCst); }
    pub fn is_paused(&self) -> bool { self.paused.load(SeqCst) }
}

impl Permit {
    pub fn cancelled(&self) -> bool { self.gate.epoch.load(SeqCst) != self.epoch }
    /// Blocks while paused; errors once cancelled.
    pub fn check(&self) -> Result<(), Halt> {
        loop {
            if self.cancelled() { return Err(Halt::Cancelled); }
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
    fn pause_blocks_and_cancel_wakes_a_paused_action() {
        let g = Gate::new();
        let p = g.permit();
        g.set_paused(true);
        let t = std::thread::spawn(move || p.check());
        std::thread::sleep(Duration::from_millis(30));
        assert!(!t.is_finished());
        g.cancel_all();
        assert_eq!(t.join().unwrap(), Err(Halt::Cancelled));
    }
}
