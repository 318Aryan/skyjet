//! The computer: Skyjet's macOS implementation of `Desktop`. It has the same surface as `skyfall-win`, and the app uses it under that name.
//! Whatever is missing says so with `NOT_YET`; nothing here pretends to have worked.
#![cfg(target_os = "macos")]
pub mod hotkeys;
mod keys;
mod tap;
pub mod watch;
pub mod web;
pub mod window;

use anyhow::{Result, bail};
use objc2_core_graphics::{CGDirectDisplayID, CGDisplayBounds, CGDisplayCopyDisplayMode, CGDisplayMode, CGEvent, CGEventSource, CGEventSourceStateID, CGGetActiveDisplayList, CGMainDisplayID, CGMouseButton};
use skyfall_core::*;
use std::{sync::Arc, time::Duration};

pub(crate) const NOT_YET: &str = "not available on Mac yet";

/// Pixels per point of a screen.
fn scale_of(d: CGDirectDisplayID) -> f64 {
    let m = CGDisplayCopyDisplayMode(d);
    let (wide, points) = (CGDisplayMode::pixel_width(m.as_deref()), CGDisplayMode::width(m.as_deref()));
    if wide == 0 || points == 0 { 1.0 } else { wide as f64 / points as f64 }
}
/// macOS counts in points, whose size in pixels differs from screen to screen. Skyjet counts in pixels of the main screen everywhere,
/// so that there is one desktop without gaps or overlaps.
pub(crate) fn scale() -> f64 { scale_of(CGMainDisplayID()) }
/// From points, counted from the top left corner of the main screen.
pub fn pixels(x: f64, y: f64, w: f64, h: f64) -> Rect { scaled(scale(), x, y, w, h) }
fn scaled(s: f64, x: f64, y: f64, w: f64, h: f64) -> Rect { let n = |v: f64| (v * s).round() as i32; Rect { x: n(x), y: n(y), w: n(w), h: n(h) } }
pub fn points(r: Rect) -> (f64, f64, f64, f64) { let s = scale(); (f64::from(r.x) / s, f64::from(r.y) / s, f64::from(r.w) / s, f64::from(r.h) / s) }

pub fn cursor() -> Option<(i32, i32)> {
    let p = CGEvent::location(Some(&*CGEvent::new(None)?));
    let r = pixels(p.x, p.y, 0.0, 0.0);
    Some((r.x, r.y))
}
/// Whether the main mouse button is down.
pub fn button_down() -> bool { CGEventSource::button_state(CGEventSourceStateID::CombinedSessionState, CGMouseButton::Left) }

/// Only Windows needs it.
pub fn set_dpi_aware() {}

/// The two letters of the user's country, such as "IN".
pub fn country() -> String { objc2_foundation::NSLocale::currentLocale().countryCode().map(|c| c.to_string()).unwrap_or_default() }

pub fn folders() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    ["Desktop", "Documents", "Downloads", "Pictures"].map(|f| format!("{home}/{f}")).join(", ")
}

/// The screen as it is, for the overlay to enlarge for a moment.
pub fn view(_: Rect, _: Vec<String>) -> Result<Vec<u8>> { bail!("looking closer is {NOT_YET}") }

/// The name the app knows it by.
pub struct WinDesktop { person: watch::UserInput }

impl WinDesktop {
    pub fn new() -> Result<Arc<Self>> { Ok(Arc::new(Self { person: watch::UserInput::watch()? })) }
    /// As in `skyfall-win`: called within milliseconds and then at most every 100 ms, on the watching thread.
    pub fn on_user_input(&self, f: impl Fn(watch::Touch) + Send + Sync + 'static) { self.person.listen(f); }
    pub fn set_own_shortcuts(&self, shortcuts: &[&str]) { self.person.set_own(shortcuts.iter().filter_map(|s| keys::parse_shortcut(s).ok()).collect()); }
    pub fn since_user_input(&self) -> Option<Duration> { self.person.last().map(|t| t.elapsed()) }
    pub fn on_apps_changed(&self, f: impl Fn() + Send + Sync + 'static) { f() }
}

impl Desktop for WinDesktop {
    fn context(&self) -> DesktopContext { DesktopContext::default() }
    fn apps(&self) -> Arc<Vec<AppEntry>> { Arc::default() }
    fn execute(&self, action: &Action, _: &Permit) -> Result<Outcome> { let _ = action; bail!("this is {NOT_YET}") }
    fn inspect(&self, _: i64) -> Result<Vec<UiElement>> { bail!("reading windows is {NOT_YET}") }
    fn element_at(&self, _: i32, _: i32) -> Result<Option<UiElement>> { bail!("reading windows is {NOT_YET}") }
    fn focused_element(&self) -> Result<Option<UiElement>> { bail!("reading windows is {NOT_YET}") }
    fn selected_text(&self) -> Result<Option<String>> { bail!("reading the selection is {NOT_YET}") }
    fn monitors(&self) -> Vec<Monitor> {
        let (mut ids, mut n) = ([0; 16], 0);
        let _ = unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n) };
        ids[..n as usize].iter().enumerate().map(|(i, &d)| {
            let b = CGDisplayBounds(d);
            Monitor { index: i as u32, rect: pixels(b.origin.x, b.origin.y, b.size.width, b.size.height), scale: scale_of(d) as f32, primary: d == CGMainDisplayID() }
        }).collect()
    }
    fn screenshot(&self, _: ShotTarget, _: u32, _: &[String]) -> Result<Screenshot> { bail!("seeing the screen is {NOT_YET}") }
    fn release_inputs(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn points_become_pixels_and_come_back() {
        assert_eq!(scaled(2.0, -10.0, 5.5, 100.0, 50.0), Rect { x: -20, y: 11, w: 200, h: 100 });
        let (x, y, w, h) = points(pixels(-10.0, 5.0, 100.0, 50.0));
        assert_eq!((x, y, w, h), (-10.0, 5.0, 100.0, 50.0));
    }
    #[test]
    fn there_is_one_main_screen_at_the_origin() {
        let d = WinDesktop::new().unwrap();
        let m = d.monitors();
        assert_eq!(m.iter().filter(|m| m.primary && (m.rect.x, m.rect.y) == (0, 0) && m.rect.w > 0).count(), 1, "{m:?}");
        assert!(cursor().is_some());
    }
}
