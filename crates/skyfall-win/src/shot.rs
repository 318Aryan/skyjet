//! Screenshots. GDI rather than Windows.Graphics.Capture, which needs five times as long to start as one picture takes; `capture` is for many.
use crate::win;
use anyhow::{Result, anyhow, ensure};
use jpeg_encoder::{ColorType, Encoder};
use skyfall_core::{Monitor, Rect, Screenshot, ShotTarget};
use std::{hash::{DefaultHasher, Hash, Hasher}, time::{Duration, Instant}};
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Gdi::*,
    Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
    UI::{HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI}, WindowsAndMessaging::{GWL_EXSTYLE, GetWindowDisplayAffinity, GetWindowLongW, IsHungAppWindow, IsWindow, WS_EX_LAYERED, MONITORINFOF_PRIMARY, PW_RENDERFULLCONTENT}},
};
use windows::core::BOOL;

unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
    unsafe { (*(out.0 as *mut Vec<HMONITOR>)).push(m) };
    true.into()
}

pub fn monitors() -> Vec<Monitor> {
    let mut found: Vec<HMONITOR> = vec![];
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut found as isize)) };
    found.into_iter().filter_map(|m| {
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dx, mut dy) = (96, 96);
        unsafe {
            if !GetMonitorInfoW(m, &mut mi).as_bool() { return None; }
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        }
        Some((win::rect(mi.rcMonitor), dx as f32 / 96.0, mi.dwFlags & MONITORINFOF_PRIMARY != 0))
    }).enumerate().map(|(i, (rect, scale, primary))| Monitor { index: i as u32, rect, scale, primary }).collect()
}

struct ScreenDc(HDC);
impl Drop for ScreenDc { fn drop(&mut self) { unsafe { ReleaseDC(None, self.0) }; } }

/// A top-down 32-bit bitmap that GDI can draw into.
pub(crate) struct Canvas { pub dc: HDC, bitmap: HBITMAP, old: HGDIOBJ, bits: *mut u8, pub w: i32, pub h: i32 }
impl Canvas {
    pub fn new(w: i32, h: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            Ok(Self { dc, bitmap, old: SelectObject(dc, bitmap.into()), bits: bits.cast(), w, h })
        }
    }
    /// From top-down BGRA pixels.
    fn of(w: i32, h: i32, bgra: &[u8]) -> Result<Self> {
        ensure!(w > 0 && h > 0 && bgra.len() == w as usize * h as usize * 4, "the picture has the wrong size");
        let c = Self::new(w, h)?;
        unsafe { std::ptr::copy_nonoverlapping(bgra.as_ptr(), c.bits, bgra.len()) };
        Ok(c)
    }
    pub fn black(&self, r: Rect) { let _ = unsafe { PatBlt(self.dc, r.x, r.y, r.w, r.h, BLACKNESS) }; }
    /// These places on the desktop, in a picture whose top left is at (x, y) there.
    pub fn black_out(&self, places: &[Rect], x: i32, y: i32) { for r in places { self.black(Rect { x: r.x - x, y: r.y - y, ..*r }); } }
    pub fn pixels(&self) -> &[u8] {
        unsafe { let _ = GdiFlush(); std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize) }
    }
    pub fn pixels_mut(&mut self) -> &mut [u8] {
        unsafe { let _ = GdiFlush(); std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize) }
    }
}
impl Drop for Canvas {
    fn drop(&mut self) { unsafe { SelectObject(self.dc, self.old); let _ = DeleteDC(self.dc); let _ = DeleteObject(self.bitmap.into()); } }
}


/// A window whose app cannot be determined counts as private.
pub(crate) fn is_private(h: HWND, excluded: &[String]) -> bool {
    win::owner(h).1.is_none_or(|a| skyfall_core::listed(&a, excluded))
}

/// Areas of private windows, ignoring that something may cover them. Includes their menus and pop-ups.
fn private_areas(excluded: &[String]) -> Vec<Rect> {
    if excluded.is_empty() { return vec![]; }
    win::top_level().into_iter().filter(|h| win::shown(*h) && !win::minimized(*h) && is_private(*h, excluded)).map(win::raw_rect).collect()
}

pub(crate) fn fit(w: i32, h: i32, max_edge: u32) -> (i32, i32) {
    let max = max_edge.clamp(1, 32_000) as i32;
    let edge = w.max(h);
    if edge <= max { return (w, h); }
    let s = |v: i32| ((v as i64 * max as i64 + edge as i64 / 2) / edge as i64).max(1) as i32;
    (s(w), s(h))
}

/// A stamp of the pixels, and the picture unless the stamp is the last one.
pub type Shot = (u64, Option<Screenshot>);

/// Encodes the part of `from` starting at (x, y) that covers `area` on screen.
fn finish(from: &Canvas, x: i32, y: i32, area: Rect, max_edge: u32, last: u64) -> Result<Shot> {
    let (w, h) = fit(area.w, area.h, max_edge);
    let small = Canvas::new(w, h)?;
    unsafe {
        SetStretchBltMode(small.dc, HALFTONE);
        ensure!(StretchBlt(small.dc, 0, 0, w, h, Some(from.dc), x, y, area.w, area.h, SRCCOPY).as_bool(), "could not scale the screenshot");
    }
    compress(small.pixels(), w, h, area, last)
}

/// `pixels` are w x h and show `area`.
pub(crate) fn compress(pixels: &[u8], w: i32, h: i32, area: Rect, last: u64) -> Result<Shot> {
    let mut hash = DefaultHasher::new();
    (pixels, w, area.x, area.y).hash(&mut hash);
    // 0 is left for "no earlier picture".
    let stamp = hash.finish().max(1);
    if stamp == last { return Ok((stamp, None)); }
    let mut jpeg = Vec::with_capacity((w * h / 4) as usize);
    Encoder::new(&mut jpeg, 80).encode(pixels, w as u16, h as u16, ColorType::Bgra)?;
    Ok((stamp, Some(Screenshot { jpeg, width: w as u32, height: h as u32, origin: (area.x, area.y), scale: area.w as f32 / w as f32 })))
}

/// Something on `area` that would be black or missing in a picture: a private app, or a window that forbids capture. What the front window hides does not count.
fn unfit(area: Rect, excluded: &[String]) -> bool {
    let front = win::root(win::foreground());
    let layered = unsafe { GetWindowLongW(front, GWL_EXSTYLE) } as u32 & WS_EX_LAYERED.0 != 0;
    let cover = (!layered && win::shown(front)).then(|| win::frame(front));
    // Listed front first, so only what comes after the front window can be hidden by it.
    let mut behind = false;
    win::top_level().into_iter().any(|h| {
        let covered = behind;
        behind |= h == front;
        if !win::shown(h) || win::minimized(h) || win::pid_of(h) == std::process::id() { return false; }
        let mut affinity = 0;
        let r = win::frame(h);
        let seen = r.w > 0 && r.h > 0 && r.x < area.x + area.w && r.y < area.y + area.h && r.x + r.w > area.x && r.y + r.h > area.y && !(covered && cover.is_some_and(|c| within(r, area, c)));
        seen && ((unsafe { GetWindowDisplayAffinity(h, &mut affinity) }.is_ok() && affinity != 0) || !excluded.is_empty() && is_private(h, excluded))
    })
}
/// Whether `cover` hides all of `r` that is on `area`.
fn within(r: Rect, area: Rect, cover: Rect) -> bool {
    let (x, y, right, bottom) = (r.x.max(area.x), r.y.max(area.y), (r.x + r.w).min(area.x + area.w), (r.y + r.h).min(area.y + area.h));
    x >= cover.x && y >= cover.y && right <= cover.x + cover.w && bottom <= cover.y + cover.h
}

/// The screen as it is, for the overlay to enlarge for a moment. A bitmap file, because making and reading one costs next to nothing.
pub fn view(area: Rect, excluded: Vec<String>) -> Result<Vec<u8>> {
    crate::timed(Duration::from_secs(1), "the picture took too long", move || view_now(area, &excluded))
}
fn view_now(area: Rect, excluded: &[String]) -> Result<Vec<u8>> {
    let fit = || { ensure!(!unfit(area, excluded), "something on this screen must not be in a picture"); Ok(()) };
    fit()?;
    let full = Canvas::new(area.w, area.h)?;
    copy_screen(&full, area, &[], &mut vec![])?;
    // Checked on both sides of the copy, in case a private window appeared meanwhile.
    fit()?;
    Ok(bitmap_file(&full))
}
fn bitmap_file(c: &Canvas) -> Vec<u8> {
    let pixels = c.pixels();
    let mut out = Vec::with_capacity(54 + pixels.len());
    out.extend(b"BM");
    for v in [54 + pixels.len() as u32, 0, 54, 40, c.w as u32, -c.h as u32, 1 | 32 << 16, 0, pixels.len() as u32, 0, 0, 0, 0] { out.extend(v.to_le_bytes()); }
    out.extend(pixels);
    out
}

/// Shrinks and encodes a picture that is not from the screen.
pub(crate) fn encode(w: i32, h: i32, bgra: &[u8], max_edge: u32) -> Result<Screenshot> {
    finish(&Canvas::of(w, h, bgra)?, 0, 0, Rect { x: 0, y: 0, w, h }, max_edge, 0)?.1.ok_or_else(|| anyhow!("no picture"))
}

pub(crate) fn monitor_rect(index: u32) -> Result<Rect> {
    Ok(monitors().into_iter().find(|m| m.index == index).ok_or_else(|| anyhow!("there is no monitor {index}"))?.rect)
}

/// Windows fades a window out for about this long after it stopped being listed as open.
pub(crate) const FADE: Duration = Duration::from_millis(500);

/// Copies `area` of the desktop to `to`, private windows in black. `private` is where those were lately, for the next picture.
pub(crate) fn copy_screen(to: &Canvas, area: Rect, excluded: &[String], private: &mut Vec<(Instant, Rect)>) -> Result<()> {
    private.retain(|(seen, _)| seen.elapsed() < FADE);
    let mut look = || private.extend(private_areas(excluded).into_iter().map(|r| (Instant::now(), r)));
    look();
    {
        let screen = ScreenDc(unsafe { GetDC(None) });
        unsafe { BitBlt(to.dc, 0, 0, area.w, area.h, Some(screen.0), area.x, area.y, SRCCOPY) }.map_err(|_| anyhow!("Windows refused the screenshot; the screen may be locked"))?;
    }
    // Looked up on both sides of the copy, in case a private window moved meanwhile.
    look();
    for (_, r) in private.iter() { to.black_out(&[*r], area.x, area.y); }
    Ok(())
}

/// What a window shows, even if others cover it, and where the visible part of it begins in that. All black if its app is private.
pub(crate) fn copy_window(h: HWND, excluded: &[String]) -> Result<(Canvas, i32, i32, Rect)> {
    ensure!(unsafe { IsWindow(Some(h)) }.as_bool(), "that window no longer exists");
    ensure!(!win::minimized(h), "that window is minimized");
    ensure!(!unsafe { IsHungAppWindow(h) }.as_bool(), "that window is not responding");
    let (outer, area) = (win::raw_rect(h), win::frame(h));
    ensure!(area.w > 0 && area.h > 0, "that window has no visible area");
    let full = Canvas::new(outer.w, outer.h)?;
    if excluded.is_empty() || !is_private(h, excluded) {
        ensure!(unsafe { PrintWindow(h, full.dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)) }.as_bool(), "that window could not be captured");
    }
    Ok((full, area.x - outer.x, area.y - outer.y, area))
}

fn monitor(index: u32, max_edge: u32, excluded: &[String], fields: &[Rect], last: u64) -> Result<Shot> {
    let area = monitor_rect(index)?;
    let full = Canvas::new(area.w, area.h)?;
    copy_screen(&full, area, excluded, &mut vec![])?;
    full.black_out(fields, area.x, area.y);
    finish(&full, 0, 0, area, max_edge, last)
}

fn window(h: HWND, max_edge: u32, excluded: &[String], fields: &[Rect], last: u64) -> Result<Shot> {
    let (full, x, y, area) = copy_window(h, excluded)?;
    full.black_out(fields, area.x - x, area.y - y);
    finish(&full, x, y, area, max_edge, last)
}

/// `fields` are places on the desktop that are blacked out as well.
pub fn take(target: ShotTarget, max_edge: u32, excluded: &[String], fields: Vec<Rect>, last: u64) -> Result<Shot> {
    let excluded = excluded.to_vec();
    crate::timed(Duration::from_secs(4), "the screenshot took too long", move || match target {
        ShotTarget::Monitor { index } => monitor(index, max_edge, &excluded, &fields, last),
        ShotTarget::Window { hwnd } => window(win::hwnd(hwnd), max_edge, &excluded, &fields, last),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_shape_and_never_enlarges() {
        assert_eq!(fit(1920, 1080, 1568), (1568, 882));
        assert_eq!(fit(1080, 1920, 960), (540, 960));
        assert_eq!(fit(800, 600, 1568), (800, 600));
        assert_eq!(fit(4000, 1, 100), (100, 1));
    }

    #[test]
    fn private_app_names_match_loosely() {
        assert!(skyfall_core::listed("protonpass", &["Proton Pass".into()]) && !skyfall_core::listed("keepass", &["keepassxc".into()]));
    }

    #[test]
    fn an_unchanged_picture_is_not_made_again() {
        let c = Canvas::new(40, 20).unwrap();
        let area = Rect { x: 0, y: 0, w: 40, h: 20 };
        c.black(area);
        let (stamp, first) = finish(&c, 0, 0, area, 20, 0).unwrap();
        assert!(first.is_some() && finish(&c, 0, 0, area, 20, stamp).unwrap().1.is_none());
        let _ = unsafe { PatBlt(c.dc, 0, 0, 9, 9, WHITENESS) };
        assert!(finish(&c, 0, 0, area, 20, stamp).unwrap().1.is_some());
    }

    #[test]
    fn a_window_behind_the_front_one_is_not_in_the_picture() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        let screen = r(0, 0, 1920, 1080);
        assert!(within(r(-8, -8, 1936, 1096), screen, screen) && within(r(100, 100, 50, 50), screen, r(90, 90, 100, 100)));
        assert!(!within(r(100, 100, 50, 50), screen, r(110, 90, 100, 100)) && !within(screen, screen, r(0, 0, 1920, 1040)));
    }

    #[test]
    fn a_bitmap_file_has_the_pixels_from_the_top() {
        let c = Canvas::new(3, 2).unwrap();
        let _ = unsafe { PatBlt(c.dc, 0, 0, 3, 1, WHITENESS) };
        let f = bitmap_file(&c);
        assert_eq!((f.len(), &f[..2], i32::from_le_bytes(f[22..26].try_into().unwrap()), u16::from_le_bytes([f[28], f[29]])), (54 + 24, &b"BM"[..], -2, 32));
        assert!(f[54..57] == [255; 3] && f[66..69] == [0; 3]);
    }

    #[test]
    fn canvas_blackout_uses_offsets() {
        let c = Canvas::new(4, 2).unwrap();
        let _ = unsafe { PatBlt(c.dc, 0, 0, 4, 2, WHITENESS) };
        c.black(Rect { x: 2, y: -5, w: 10, h: 6 });
        let lit: Vec<bool> = c.pixels().chunks(4).map(|p| p[0] != 0).collect();
        assert_eq!(lit, [true, true, false, false, true, true, true, true]);
    }
}
