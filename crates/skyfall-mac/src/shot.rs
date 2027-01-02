//! Pictures of the screen through ScreenCaptureKit, which leaves out the windows of private apps itself.
use crate::{ax, pixels, points, win};
use anyhow::{Result, anyhow, bail, ensure};
use block2::RcBlock;
use objc2::{AnyThread, rc::Retained};
use objc2_core_foundation::{CGRect, CFRetained};
use objc2_core_graphics::{CGDataProvider, CGImage, CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{SCContentFilter, SCRunningApplication, SCScreenshotManager, SCShareableContent, SCStreamConfiguration};
use skyfall_core::{Rect, Screenshot, ShotTarget, guard::{self, overlap}, listed};
use std::{sync::mpsc, time::Duration};

/// For handing a finished object from the thread that macOS answers on to the one that asked.
struct Hand<T>(T);
unsafe impl<T> Send for Hand<T> {}

pub const LATE: Duration = Duration::from_secs(5);

fn permitted() -> Result<()> {
    if CGPreflightScreenCaptureAccess() { return Ok(()); }
    // Puts Skyjet into the list in System Settings, and asks once.
    CGRequestScreenCaptureAccess();
    bail!("macOS does not let Skyjet see the screen. Allow Skyjet in System Settings, Privacy & Security, Screen & System Audio Recording, then start Skyjet again")
}
/// Whether there may be a picture of it.
pub fn allowed(target: ShotTarget, excluded: &[String]) -> Result<()> {
    permitted()?;
    if let ShotTarget::Window { hwnd } = target { ensure!(!listed(&win::app_of(win::open(hwnd)?.pid()), excluded), "this app is private, so there is no picture of it"); }
    Ok(())
}

fn reason(e: *mut NSError) -> String { unsafe { e.as_ref() }.map_or("macOS gave no picture".into(), |e| e.localizedDescription().to_string()) }

fn content() -> Result<Retained<SCShareableContent>> {
    let (tx, rx) = mpsc::channel();
    let done = RcBlock::new(move |c: *mut SCShareableContent, e: *mut NSError| { let _ = tx.send(Hand(unsafe { Retained::retain(c) }.ok_or_else(|| reason(e)))); });
    unsafe { SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(false, true, &done) };
    rx.recv_timeout(LATE).map_err(|_| anyhow!("the picture took too long"))?.0.map_err(|e| anyhow!(e))
}

/// Of the screen with the middle of `area`, only what is inside of it.
pub fn place(target: ShotTarget) -> Result<Rect> {
    match target {
        ShotTarget::Monitor { index } => crate::screens().into_iter().find(|m| m.index == index).map(|m| m.rect).ok_or_else(|| anyhow!("there is no monitor {index}")),
        ShotTarget::Window { hwnd } => win::open(hwnd)?.frame().map(ax::to_rect).ok_or_else(|| anyhow!("that window no longer exists")),
    }
}

/// Apps that are running and must not be seen. Skyjet's own drawings are left out too.
fn hidden(pid: i32, excluded: &[String]) -> bool { pid == std::process::id() as i32 || listed(&win::app_of(pid), excluded) }

pub fn take(target: ShotTarget, max_edge: u32, excluded: &[String]) -> Result<Screenshot> {
    allowed(target, excluded)?;
    let (wanted, black) = (place(target)?, secrets(target, excluded));
    let p = picture(wanted, max_edge, excluded, &black)?;
    Ok(Screenshot { jpeg: jpeg(&p.bgra, p.w, p.h, 80)?, width: p.w as u32, height: p.h as u32, origin: (p.shown.x, p.shown.y), scale: p.shown.w as f32 / p.w as f32 })
}

/// The screen as it is, for the overlay to enlarge for a moment.
pub fn view(area: Rect, excluded: Vec<String>) -> Result<Vec<u8>> {
    permitted()?;
    let begun = std::time::Instant::now();
    // It would show what is behind a private window, so there is none at all.
    let fit = || { ensure!(!win::drawn().iter().any(|d| overlap(ax::to_rect(d.frame), area).is_some() && d.pid != std::process::id() as i32 && listed(&win::app_of(d.pid), &excluded)), "something on this screen must not be in a picture"); Ok(()) };
    fit()?;
    let p = picture(area, u32::MAX, &excluded, &[])?;
    fit()?;
    let jpeg = jpeg(&p.bgra, p.w, p.h, 92)?;
    tracing::debug!("a closer look at {}x{} after {} ms", p.w, p.h, begun.elapsed().as_millis());
    Ok(jpeg)
}

/// The part of the desktop as a PNG file.
pub fn still(target: ShotTarget, part: Rect, excluded: &[String]) -> Result<Vec<u8>> {
    let p = picture(part, u32::MAX, excluded, &secrets(target, excluded))?;
    let mut out = vec![];
    let mut png = png::Encoder::new(&mut out, p.w as u32, p.h as u32);
    png.set_color(png::ColorType::Rgb);
    let rgb: Vec<u8> = p.bgra.as_chunks::<4>().0.iter().flat_map(|[b, g, r, _]| [*r, *g, *b]).collect();
    png.write_header()?.write_image_data(&rgb)?;
    Ok(out)
}

/// What a recording is made of: a window wherever it goes, or a screen without private apps and Skyjet's own drawings.
pub fn filter(target: ShotTarget, excluded: &[String]) -> Result<Retained<SCContentFilter>> {
    let all = content()?;
    match target {
        ShotTarget::Window { hwnd } => {
            let window = unsafe { all.windows() }.iter().find(|w| i64::from(unsafe { w.windowID() }) == hwnd).ok_or_else(|| anyhow!("that window is not on the screen"))?;
            Ok(unsafe { SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &window) })
        }
        ShotTarget::Monitor { .. } => without(&all, place(target)?, excluded).map(|f| f.0),
    }
}
/// The screen with the middle of `wanted`, the apps left out of it, and where it is.
fn without(all: &SCShareableContent, wanted: Rect, excluded: &[String]) -> Result<(Retained<SCContentFilter>, Vec<i32>, CGRect)> {
    let contains = |r: CGRect, (x, y): (f64, f64)| x >= r.origin.x && y >= r.origin.y && x < r.origin.x + r.size.width && y < r.origin.y + r.size.height;
    let (x, y, w, h) = points(wanted);
    let displays = unsafe { all.displays() };
    let display = displays.iter().find(|d| contains(unsafe { d.frame() }, (x + w / 2.0, y + h / 2.0))).ok_or_else(|| anyhow!("this window is not on any screen"))?;
    let out: Vec<Retained<SCRunningApplication>> = unsafe { all.applications() }.iter().filter(|a| hidden(unsafe { a.processID() }, excluded)).collect();
    let filter = unsafe { SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(SCContentFilter::alloc(), &display, &NSArray::from_retained_slice(&out), &NSArray::new()) };
    Ok((filter, out.iter().map(|a| unsafe { a.processID() }).collect(), unsafe { display.frame() }))
}

/// Top-down BGRA without gaps. `shown`: which part of the desktop it is.
struct Picture { bgra: Vec<u8>, w: usize, h: usize, shown: Rect }
pub fn jpeg(bgra: &[u8], w: usize, h: usize, quality: u8) -> Result<Vec<u8>> {
    let mut out = vec![];
    jpeg_encoder::Encoder::new(&mut out, quality).encode(bgra, u16::try_from(w)?, u16::try_from(h)?, jpeg_encoder::ColorType::Bgra)?;
    Ok(out)
}
fn picture(wanted: Rect, max_edge: u32, excluded: &[String], black: &[Rect]) -> Result<Picture> {
    let (x, y, w, h) = points(wanted);
    let (filter, left_out, screen) = without(&*content()?, wanted, excluded)?;
    // The part that is on this screen, in points.
    let (left, top) = (x.max(screen.origin.x), y.max(screen.origin.y));
    let (right, bottom) = ((x + w).min(screen.origin.x + screen.size.width), (y + h).min(screen.origin.y + screen.size.height));
    ensure!(right - left >= 1.0 && bottom - top >= 1.0, "nothing of it is on the screen");
    let shown = pixels(left, top, right - left, bottom - top);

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
    for r in black { blacken(&mut bgra, w * 4, (w, h), Rect { x: r.x - shown.x, y: r.y - shown.y, ..*r }, scale); }
    Ok(Picture { bgra, w, h, shown })
}

/// `row`: how many bytes one row takes.
pub fn blacken(bgra: &mut [u8], row: usize, (w, h): (usize, usize), r: Rect, scale: f32) {
    let at = |v: i32, max: usize, up: bool| { let v = v as f32 / scale; (if up { v.ceil() } else { v.floor() }).clamp(0.0, max as f32) as usize };
    let (left, right) = (at(r.x, w, false), at(r.x + r.w, w, true));
    for y in at(r.y, h, false)..at(r.y + r.h, h, true) { bgra[y * row + left * 4..y * row + right * 4].fill(0); }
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
        blacken(&mut p, 16, (4, 4), Rect { x: 2, y: 2, w: 2, h: 4 }, 2.0);
        assert_eq!((0..16).filter(|i| p[i * 4] == 0).collect::<Vec<_>>(), [5, 9]);
        blacken(&mut p, 16, (4, 4), Rect { x: -50, y: 6, w: 500, h: 900 }, 2.0);
        assert!(p[3 * 4 * 4..].iter().all(|b| *b == 0) && p[0] == 9);
    }
}
