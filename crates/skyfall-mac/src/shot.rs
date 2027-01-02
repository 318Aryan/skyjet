//! Pictures of the screen through ScreenCaptureKit, which leaves out the windows of private apps itself.
use crate::{ax, pixels, points, win};
use anyhow::{Result, anyhow, bail, ensure};
use block2::RcBlock;
use objc2::{AnyThread, rc::Retained};
use objc2_core_foundation::{CGRect, CFRetained};
use objc2_core_graphics::{CGDataProvider, CGImage, CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{SCContentFilter, SCRunningApplication, SCScreenshotManager, SCShareableContent, SCStreamConfiguration};
use skyfall_core::{Rect, Screenshot, ShotTarget, guard, listed};
use std::{sync::mpsc, time::Duration};

/// For handing a finished object from the thread that macOS answers on to the one that asked.
struct Hand<T>(T);
unsafe impl<T> Send for Hand<T> {}

const LATE: Duration = Duration::from_secs(5);

fn allowed() -> Result<()> {
    if CGPreflightScreenCaptureAccess() { return Ok(()); }
    // Puts Skyjet into the list in System Settings, and asks once.
    CGRequestScreenCaptureAccess();
    bail!("macOS does not let Skyjet see the screen. Allow Skyjet in System Settings, Privacy & Security, Screen & System Audio Recording, then start Skyjet again")
}

fn reason(e: *mut NSError) -> String { unsafe { e.as_ref() }.map_or("macOS gave no picture".into(), |e| e.localizedDescription().to_string()) }

fn content() -> Result<Retained<SCShareableContent>> {
    let (tx, rx) = mpsc::channel();
    let done = RcBlock::new(move |c: *mut SCShareableContent, e: *mut NSError| { let _ = tx.send(Hand(unsafe { Retained::retain(c) }.ok_or_else(|| reason(e)))); });
    unsafe { SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(false, true, &done) };
    rx.recv_timeout(LATE).map_err(|_| anyhow!("the picture took too long"))?.0.map_err(|e| anyhow!(e))
}

/// Of the screen with the middle of `area`, only what is inside of it.
fn place(target: ShotTarget) -> Result<Rect> {
    match target {
        ShotTarget::Monitor { index } => crate::screens().into_iter().find(|m| m.index == index).map(|m| m.rect).ok_or_else(|| anyhow!("there is no monitor {index}")),
        ShotTarget::Window { hwnd } => win::open(hwnd)?.frame().map(ax::to_rect).ok_or_else(|| anyhow!("that window no longer exists")),
    }
}

/// Apps that are running and must not be seen. Skyjet's own drawings are left out too.
fn hidden(pid: i32, excluded: &[String]) -> bool { pid == std::process::id() as i32 || listed(&win::app_of(pid), excluded) }

pub fn take(target: ShotTarget, max_edge: u32, excluded: &[String]) -> Result<Screenshot> {
    allowed()?;
    if let ShotTarget::Window { hwnd } = target { ensure!(!listed(&win::app_of(win::open(hwnd)?.pid()), excluded), "this app is private, so there is no picture of it"); }
    let (wanted, black) = (place(target)?, secrets(target, excluded));
    let all = content()?;
    let contains = |r: CGRect, (x, y): (f64, f64)| x >= r.origin.x && y >= r.origin.y && x < r.origin.x + r.size.width && y < r.origin.y + r.size.height;
    let (x, y, w, h) = points(wanted);
    let displays = unsafe { all.displays() };
    let display = displays.iter().find(|d| contains(unsafe { d.frame() }, (x + w / 2.0, y + h / 2.0))).ok_or_else(|| anyhow!("this window is not on any screen"))?;
    let screen = unsafe { display.frame() };
    // The part that is on this screen, in points.
    let (left, top) = (x.max(screen.origin.x), y.max(screen.origin.y));
    let (right, bottom) = ((x + w).min(screen.origin.x + screen.size.width), (y + h).min(screen.origin.y + screen.size.height));
    ensure!(right - left >= 1.0 && bottom - top >= 1.0, "nothing of it is on the screen");
    let shown = pixels(left, top, right - left, bottom - top);

    let apps = unsafe { all.applications() };
    let out: Vec<Retained<SCRunningApplication>> = apps.iter().filter(|a| hidden(unsafe { a.processID() }, excluded)).collect();
    let left_out: Vec<i32> = out.iter().map(|a| unsafe { a.processID() }).collect();
    let filter = unsafe { SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(SCContentFilter::alloc(), &display, &NSArray::from_retained_slice(&out), &NSArray::new()) };
    let scale = (f64::from(shown.w.max(shown.h)) / f64::from(max_edge.max(1))).max(1.0);
    let (width, height) = ((f64::from(shown.w) / scale).round().max(1.0) as usize, (f64::from(shown.h) / scale).round().max(1.0) as usize);
    let config = unsafe { SCStreamConfiguration::new() };
    unsafe {
        config.setWidth(width); config.setHeight(height); config.setShowsCursor(false); config.setScalesToFit(true);
        config.setSourceRect(CGRect { origin: objc2_core_foundation::CGPoint { x: left - screen.origin.x, y: top - screen.origin.y }, size: objc2_core_foundation::CGSize { width: right - left, height: bottom - top } });
    }
    let (tx, rx) = mpsc::channel();
    let done = RcBlock::new(move |i: *mut CGImage, e: *mut NSError| { let _ = tx.send(Hand(std::ptr::NonNull::new(i).map(|i| unsafe { CFRetained::retain(i) }).ok_or_else(|| reason(e)))); });
    unsafe { SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(&filter, &config, Some(&done)) };
    let image = rx.recv_timeout(LATE).map_err(|_| anyhow!("the picture took too long"))?.0.map_err(|e| anyhow!(e))?;
    // A private app that started meanwhile was not in the list yet.
    ensure!(!win::drawn().iter().any(|d| !left_out.contains(&d.pid) && d.pid != std::process::id() as i32 && listed(&win::app_of(d.pid), excluded)), "something on this screen must not be in a picture");

    let (w, h, stride) = (CGImage::width(Some(&image)), CGImage::height(Some(&image)), CGImage::bytes_per_row(Some(&image)));
    let data = CGDataProvider::data(CGImage::data_provider(Some(&image)).as_deref()).ok_or_else(|| anyhow!("macOS gave no picture"))?.to_vec();
    ensure!(w > 0 && h > 0 && CGImage::bits_per_pixel(Some(&image)) == 32 && data.len() >= stride * (h - 1) + w * 4, "macOS gave a picture of an unknown kind");
    let mut bgra: Vec<u8> = data.chunks(stride).take(h).flat_map(|row| &row[..w * 4]).copied().collect();
    let scale = shown.w as f32 / w as f32;
    for r in black { blacken(&mut bgra, (w, h), Rect { x: r.x - shown.x, y: r.y - shown.y, ..r }, scale); }
    let mut jpeg = vec![];
    jpeg_encoder::Encoder::new(&mut jpeg, 80).encode(&bgra, u16::try_from(w)?, u16::try_from(h)?, jpeg_encoder::ColorType::Bgra)?;
    Ok(Screenshot { jpeg, width: w as u32, height: h as u32, origin: (shown.x, shown.y), scale })
}

fn blacken(bgra: &mut [u8], (w, h): (usize, usize), r: Rect, scale: f32) {
    let at = |v: i32, max: usize, up: bool| { let v = v as f32 / scale; (if up { v.ceil() } else { v.floor() }).clamp(0.0, max as f32) as usize };
    let (left, right) = (at(r.x, w, false), at(r.x + r.w, w, true));
    for y in at(r.y, h, false)..at(r.y + r.h, h, true) { bgra[(y * w + left) * 4..(y * w + right) * 4].fill(0); }
}

/// Where passwords, codes and card numbers are entered. A window that does not answer in time is shown: macOS draws passwords as dots anyway.
fn secrets(target: ShotTarget, excluded: &[String]) -> Vec<Rect> {
    win::list().into_iter().filter(|w| !w.minimized && !listed(&w.app, excluded) && match target { ShotTarget::Window { hwnd } => w.hwnd == hwnd, _ => true })
        .filter_map(|w| Some(ax::read(&win::open(w.hwnd).ok()?, win::editor(&w.app), Duration::from_millis(700)))).flatten().map(|(e, _)| e).filter(guard::secret_field).map(|e| e.rect).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_secret_field_goes_black_and_nothing_else() {
        let mut p = vec![9u8; 4 * 4 * 4];
        blacken(&mut p, (4, 4), Rect { x: 2, y: 2, w: 2, h: 4 }, 2.0);
        assert_eq!((0..16).filter(|i| p[i * 4] == 0).collect::<Vec<_>>(), [5, 9]);
        blacken(&mut p, (4, 4), Rect { x: -50, y: 6, w: 500, h: 900 }, 2.0);
        assert!(p[3 * 4 * 4..].iter().all(|b| *b == 0) && p[0] == 9);
    }
}
