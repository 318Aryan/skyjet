//! Whether the person is touching the mouse or keyboard.
use crate::{hotkeys::pressed, keys::{Combo, ESC, TAB}, tap::{self, Tap}};
use anyhow::Result;
use objc2_core_graphics::{CGEvent, CGEventField, CGEventType};
use skyfall_core::lock;
use std::{sync::{Arc, Mutex, OnceLock}, time::{Duration, Instant}};

/// Marks Skyjet's own input.
pub(crate) const MARK: i64 = 0x534B_5946;

/// How the person took over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch { Mouse, Key, Esc, /** `quiet`: how long the mouse and keyboard had rested before it. */ Tab { quiet: Option<Duration> } }

type Listener = Box<dyn Fn(Touch) + Send + Sync>;

#[derive(Default)]
struct Shared { last: Mutex<Option<Instant>>, listener: OnceLock<Listener>, /** Skyjet's own shortcuts. */ own: Mutex<Vec<Combo>> }

/// Net movement in points that means a hand is steering. A knock on the desk mostly cancels itself out.
const STEER: i64 = 40;
/// Movement with a longer gap than this starts counting afresh.
const REST: Duration = Duration::from_millis(200);
const TELL_EVERY: Duration = Duration::from_millis(100);

/// Decides what counts as the person taking over. Looks at a key only to skip Skyjet's own shortcuts, and to know Esc and Tab.
#[derive(Default)]
struct Judge { moved: (i64, i64), at: Option<Instant>, steering: bool, own_key: Option<u16> }

impl Judge {
    fn moved(&mut self, (x, y): (i64, i64), now: Instant) -> bool {
        if self.at.replace(now).is_none_or(|t| now - t > REST) { (self.moved, self.steering) = ((0, 0), false); }
        self.moved = (self.moved.0 + x, self.moved.1 + y);
        self.steering |= self.moved.0.abs().max(self.moved.1.abs()) >= STEER;
        self.steering
    }
    /// The modifiers alone never come here. A held shortcut still repeats when its modifiers are let go first.
    fn key(&mut self, (mods, code): Combo, again: bool, own: &[Combo]) -> Option<Touch> {
        if own.contains(&(mods, code)) { self.own_key = Some(code); } else if !again { self.own_key = None; }
        if self.own_key == Some(code) { return None; }
        Some(match code { ESC if mods == 0 && !again => Touch::Esc, TAB if mods == 0 && !again => Touch::Tab { quiet: None }, _ => Touch::Key })
    }
}

pub struct UserInput { _tap: Tap, shared: Arc<Shared> }

impl UserInput {
    pub fn watch() -> Result<Self> {
        let shared = Arc::<Shared>::default();
        let theirs = shared.clone();
        let state = Mutex::new((Judge::default(), None::<Instant>));
        use CGEventType as T;
        // The wheel turns what is under the pointer, which is no reason to let go.
        let all = [T::MouseMoved, T::LeftMouseDown, T::RightMouseDown, T::OtherMouseDown, T::LeftMouseDragged, T::RightMouseDragged, T::OtherMouseDragged, T::KeyDown];
        let tap = tap::listen("skyfall-takeover", tap::mask(&all), move |kind, e| {
            let field = |f| CGEvent::integer_value_field(Some(e), f);
            if field(CGEventField::EventSourceUserData) == MARK { return; }
            let (mut s, now) = (lock(&state), Instant::now());
            let touch = match kind {
                T::KeyDown => s.0.key(pressed(e), field(CGEventField::KeyboardEventAutorepeat) != 0, &lock(&theirs.own)),
                T::MouseMoved | T::LeftMouseDragged | T::RightMouseDragged | T::OtherMouseDragged => s.0.moved((field(CGEventField::MouseEventDeltaX), field(CGEventField::MouseEventDeltaY)), now).then_some(Touch::Mouse),
                _ => Some(Touch::Mouse),
            };
            let Some(mut touch) = touch else { return };
            let before = lock(&theirs.last).replace(now);
            if let Touch::Tab { quiet } = &mut touch { *quiet = before.map(|t| now - t); }
            if let Some(f) = theirs.listener.get() && (matches!(touch, Touch::Esc | Touch::Tab { .. }) || s.1.is_none_or(|t| now - t > TELL_EVERY)) { s.1 = Some(now); f(touch); }
        })?;
        Ok(Self { _tap: tap, shared })
    }
    pub fn last(&self) -> Option<Instant> { *lock(&self.shared.last) }
    /// Only the first listener is kept.
    pub fn listen(&self, f: impl Fn(Touch) + Send + Sync + 'static) { let _ = self.shared.listener.set(Box::new(f)); }
    pub fn set_own(&self, shortcuts: Vec<Combo>) { *lock(&self.shared.own) = shortcuts; }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{CONTROL, OPTION};

    #[test]
    fn a_steered_mouse_counts_but_a_knock_does_not() {
        let (mut j, t) = (Judge::default(), Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        for (i, x) in [12, -9, 15, -14, 6].into_iter().enumerate() { assert!(!j.moved((x, 0), at(i as u64 * 8)), "a knock"); }
        assert!(!j.moved((30, 0), at(1000)) && !j.moved((30, 0), at(2000)), "two small ones far apart");
        assert!(j.moved((15, 0), at(2008)) && j.moved((-30, 0), at(2016)), "steering goes on until the hand rests");
        assert!(!j.moved((1, 0), at(3000)));
    }
    #[test]
    fn keys_count_except_our_own_shortcuts() {
        let (mut j, own) = (Judge::default(), [(CONTROL | OPTION, 49)]);
        assert_eq!(j.key((0, 0), false, &own), Some(Touch::Key));
        assert_eq!(j.key((CONTROL | OPTION, 49), false, &own), None);
        assert_eq!(j.key((0, 49), true, &own), None, "held on after letting go of Control");
        assert_eq!(j.key((0, 49), false, &own), Some(Touch::Key));
        assert_eq!((j.key((0, ESC), false, &own), j.key((0, ESC), true, &own)), (Some(Touch::Esc), Some(Touch::Key)));
        assert_eq!(j.key((crate::keys::COMMAND, TAB), false, &own), Some(Touch::Key), "Command+Tab is no Tab");
    }
}
