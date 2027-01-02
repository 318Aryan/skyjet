//! Stills and recordings kept as files. ScreenCaptureKit leaves out private apps, and `guard` watches for what else must not be in a recording.
use crate::{files, frames::{Frames, Picture}, guard::Guard, points, shot, win};
use anyhow::{Context, Result, anyhow, bail, ensure};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{AnyThread, rc::{Retained, autoreleasepool}, runtime::{AnyObject, ProtocolObject}};
use objc2_av_foundation::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_media::CMTime;
use objc2_core_video::kCVPixelFormatType_32BGRA;
use objc2_foundation::{NSDictionary, NSError, NSNumber, NSString, NSURL};
use objc2_screen_capture_kit::{SCStream, SCStreamConfiguration, SCStreamOutputType};
use skyfall_core::{Halt, Outcome, Permit, Rect, ShotTarget, guard::{Sight, overlap}};
use std::{fs::File, path::{Path, PathBuf}, sync::mpsc, time::{Duration, Instant}};

const FPS: u32 = 30;

pub fn keep(target: ShotTarget, area: Option<Rect>, seconds: u32, excluded: &[String], permit: &Permit) -> Result<Outcome> {
    shot::allowed(target, excluded)?;
    let whole = shot::place(target)?;
    let part = area.map_or(Some(whole), |a| overlap(a, whole)).context("that area is not in the window or screen")?;
    let folder = files::home().join(if seconds == 0 { "Pictures" } else { "Movies" }).join("Skyjet");
    std::fs::create_dir_all(&folder).with_context(|| format!("could not create {}", folder.display()))?;
    permit.check()?;
    if seconds == 0 {
        let png = shot::still(target, part, excluded)?;
        permit.check()?;
        let path = reserve(&folder, "Screenshot", "png")?;
        std::fs::write(&path, png).inspect_err(|_| forget(&path))?;
        return Ok(saved(&path, format!("Saved the picture as {}", path.display())));
    }
    let path = reserve(&folder, "Recording", "mp4")?;
    let (length, hidden) = film(&path, target, whole, part, seconds, excluded, permit).inspect_err(|_| forget(&path))?;
    let hidden = hidden.map_or(String::new(), |why| format!(". It is black while {why} was in sight"));
    Ok(saved(&path, format!("Saved a recording of {length:.1} s as {}{hidden}", path.display())))
}
fn saved(path: &Path, detail: String) -> Outcome { Outcome { verified: true, detail, data: serde_json::json!({"path": path.display().to_string()}) } }
fn forget(path: &Path) { if std::fs::remove_file(path).is_err() && path.exists() { tracing::warn!("an unfinished recording could not be deleted"); } }

/// A new empty file with the date and time in its name.
fn reserve(folder: &Path, what: &str, ending: &str) -> Result<PathBuf> {
    let (now, mut t) = (unsafe { libc::time(std::ptr::null_mut()) }, unsafe { std::mem::zeroed::<libc::tm>() });
    unsafe { libc::localtime_r(&now, &mut t) };
    let name = format!("{what} {}-{:02}-{:02} {:02}.{:02}.{:02}", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec);
    let mut n = 1;
    loop {
        let path = folder.join(if n == 1 { format!("{name}.{ending}") } else { format!("{name} ({n}).{ending}") });
        match File::create_new(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e).with_context(|| format!("could not write to {}", folder.display())),
        }
    }
}

/// What is black in a picture: these places on the desktop, or all of it.
#[derive(Clone, Debug, PartialEq)]
enum Black { Places(Vec<Rect>), All }
impl Black {
    fn and(self, other: &Black) -> Black {
        match (self, other) { (Black::Places(mut a), Black::Places(b)) => { a.extend(b.iter().filter(|r| !a.contains(r)).copied().collect::<Vec<_>>()); Black::Places(a) } _ => Black::All }
    }
}

/// Stops the video when dropped.
struct Stream(Retained<SCStream>);
impl Drop for Stream { fn drop(&mut self) { unsafe { self.0.stopCaptureWithCompletionHandler(None) }; } }

/// Returns its length in seconds and why some of it is black. Ends early when the window is closed.
fn film(path: &Path, target: ShotTarget, whole: Rect, part: Rect, seconds: u32, excluded: &[String], permit: &Permit) -> Result<(f64, Option<&'static str>)> {
    ensure!(part.w >= 64 && part.h >= 64, "that is too small to record");
    // H.264 goes up to 4096 x 2304, in blocks of 2 x 2.
    let scale = (f64::from(part.w.max(part.h)) / 4096.0).max(f64::from(part.w.min(part.h)) / 2304.0).max(1.0);
    let (w, h) = ((f64::from(part.w) / scale) as usize & !1, (f64::from(part.h) / scale) as usize & !1);
    let guard = Guard::new(target, excluded.to_vec(), None);
    let frames = Frames::new();
    let config = unsafe { SCStreamConfiguration::new() };
    let (x, y, pw, ph) = points(Rect { x: part.x - whole.x, y: part.y - whole.y, ..part });
    unsafe {
        config.setWidth(w); config.setHeight(h); config.setShowsCursor(true); config.setScalesToFit(true); config.setIgnoreShadowsSingleWindow(true);
        config.setSourceRect(CGRect { origin: CGPoint { x, y }, size: CGSize { width: pw, height: ph } });
        config.setPixelFormat(kCVPixelFormatType_32BGRA); config.setMinimumFrameInterval(CMTime::new(1, FPS as i32)); config.setQueueDepth(6);
    }
    let said = |e: Retained<NSError>| anyhow!("macOS could not record the screen: {}", e.localizedDescription());
    let stream = Stream(unsafe { SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &*shot::filter(target, excluded)?, &config, Some(ProtocolObject::from_ref(&*frames))) });
    unsafe { stream.0.addStreamOutput_type_sampleHandlerQueue_error(ProtocolObject::from_ref(&*frames), SCStreamOutputType::Screen, Some(&DispatchQueue::new("app.skyfall.frames", None))) }.map_err(said)?;
    let (tx, rx) = mpsc::channel();
    let done = RcBlock::new(move |e: *mut NSError| { let _ = tx.send(unsafe { e.as_ref() }.map(|e| e.localizedDescription().to_string())); });
    unsafe { stream.0.startCaptureWithCompletionHandler(Some(&done)) };
    if let Some(why) = rx.recv_timeout(shot::LATE).map_err(|_| anyhow!("macOS did not start the recording in time"))? { bail!("macOS could not record the screen: {why}"); }

    // It makes the file itself.
    std::fs::remove_file(path)?;
    let movie = Movie::new(path, w, h)?;
    let (begun, mut start, mut hidden) = (Instant::now(), None::<Instant>, None);
    // The newest picture, whether it is in the file yet, and the windows around the moment it came.
    let (mut newest, mut fresh, mut look) = (None::<Picture>, false, None);
    // Windows may have been elsewhere when a picture was taken, a moment before it came.
    let (mut before, mut shown) = (Black::Places(vec![]), None::<Black>);
    let mut number = 0;
    let length = loop {
        let tick = Instant::now();
        let at = start.map_or(0.0, |s| s.elapsed().as_secs_f64());
        if at >= f64::from(seconds) { break f64::from(seconds); }
        if permit.cancelled() { return Err(Halt::Cancelled.into()); }
        let gone = frames.ended() || number % (FPS / 2) == 0 && matches!(target, ShotTarget::Window { hwnd } if win::drawn_as(hwnd).is_none());
        number += 1;
        if gone { ensure!(start.is_some(), "that window no longer exists"); break at; }
        ensure!(start.is_some() || begun.elapsed() < shot::LATE + Duration::from_secs(5), "macOS gave no picture to record");
        autoreleasepool(|_| -> Result<()> {
            let mut l = look.take().unwrap_or_else(|| { let l = guard.look(); if let Some(p) = frames.take() { (newest, fresh) = (Some(p), true); } l });
            let now = match guard.check(&mut l) {
                // Something on it has not been read yet, so it is asked about the same picture again.
                Sight::Wait => { look = Some(l); return Ok(()); }
                Sight::Pause(why) => { hidden = Some(why); Black::All }
                Sight::Black(places) => Black::Places(places),
                Sight::Show => Black::Places(vec![]),
            };
            let black = now.clone().and(&before);
            before = now;
            let Some(picture) = &newest else { return Ok(()) };
            if (fresh || shown.as_ref() != Some(&black)) && movie.ready() {
                let p = covered(picture, &black, part, (w, h))?;
                // The time begins before the first one, which takes long to write.
                start.get_or_insert(tick);
                movie.add(&p, at)?;
                (fresh, shown) = (false, Some(black));
            }
            Ok(())
        })?;
        // Two pictures must not have the same moment.
        std::thread::sleep((tick + Duration::from_secs(1) / FPS).saturating_duration_since(Instant::now()));
    };
    drop(stream);
    movie.finish(length, permit)?;
    Ok((length, hidden))
}

/// shortcut: a page that turns into a sign-in page is in the file until it has been read, some 0.1 to 0.5 s, as on Windows.
fn covered(p: &Picture, black: &Black, part: Rect, (w, h): (usize, usize)) -> Result<Picture> {
    if matches!(black, Black::Places(v) if v.is_empty()) { return Ok(Picture(p.0.clone())); }
    let to = Picture::new(w, h)?;
    to.pixels(|bytes, row| -> Result<()> {
        bytes.fill(0);
        let Black::Places(places) = black else { return Ok(()) };
        p.pixels(|from, of| for (a, b) in bytes.chunks_mut(row).zip(from.chunks(of)) { a[..w * 4].copy_from_slice(&b[..w * 4]); })?;
        for r in places { shot::blacken(bytes, row, (w, h), Rect { x: r.x - part.x, y: r.y - part.y, ..*r }, part.w as f32 / w as f32); }
        Ok(())
    })??;
    Ok(to)
}

fn any(o: &impl AsRef<AnyObject>) -> &AnyObject { o.as_ref() }

/// An MP4 file without sound. A file that was not finished is cancelled when this is dropped.
struct Movie { writer: Retained<AVAssetWriter>, input: Retained<AVAssetWriterInput>, pictures: Retained<AVAssetWriterInputPixelBufferAdaptor> }
impl Movie {
    fn new(path: &Path, w: usize, h: usize) -> Result<Self> {
        let word = |s: Option<&'static NSString>| s.context("macOS cannot write a video");
        let number = |n: usize| NSNumber::new_usize(n);
        unsafe {
            // A minute of a full HD screen stays below the 25 MB that mail services take.
            let rate = number((w * h * 3 / 2).max(500_000));
            let pace = NSDictionary::<NSString, AnyObject>::from_slices(&[word(AVVideoAverageBitRateKey)?], &[any(&*rate)]);
            let (w, h) = (number(w), number(h));
            let how = NSDictionary::<NSString, AnyObject>::from_slices(
                &[word(AVVideoCodecKey)?, word(AVVideoWidthKey)?, word(AVVideoHeightKey)?, word(AVVideoCompressionPropertiesKey)?],
                &[any(word(AVVideoCodecTypeH264)?), any(&*w), any(&*h), any(&*pace)]);
            let writer = AVAssetWriter::assetWriterWithURL_fileType_error(&NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy())), AVFileTypeMPEG4.context("macOS cannot write a video")?)
                .map_err(|e| anyhow!("could not write the recording: {}", e.localizedDescription()))?;
            let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(AVMediaTypeVideo.context("macOS cannot write a video")?, Some(&how));
            input.setExpectsMediaDataInRealTime(true);
            let pictures = AVAssetWriterInputPixelBufferAdaptor::assetWriterInputPixelBufferAdaptorWithAssetWriterInput_sourcePixelBufferAttributes(&input, None);
            let movie = Self { writer, input, pictures };
            ensure!(movie.writer.canAddInput(&movie.input), "macOS cannot write a video of this size");
            movie.writer.addInput(&movie.input);
            ensure!(movie.writer.startWriting(), "{}", movie.why());
            movie.writer.startSessionAtSourceTime(CMTime::new(0, 600));
            Ok(movie)
        }
    }
    fn why(&self) -> String { format!("could not write the recording: {}", unsafe { self.writer.error() }.map_or("macOS did not say why".into(), |e| format!("{} ({})", e.localizedDescription(), e.code()))) }
    fn ready(&self) -> bool { unsafe { self.input.isReadyForMoreMediaData() } }
    /// Shown from `at` seconds on until the next one.
    fn add(&self, p: &Picture, at: f64) -> Result<()> {
        ensure!(unsafe { self.pictures.appendPixelBuffer_withPresentationTime(&p.0, CMTime::new((at * 600.0) as i64, 600)) }, "{}", self.why());
        Ok(())
    }
    fn finish(&self, length: f64, permit: &Permit) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        let done = RcBlock::new(move || { let _ = tx.send(()); });
        unsafe { self.input.markAsFinished(); self.writer.endSessionAtSourceTime(CMTime::new((length * 600.0) as i64, 600)); self.writer.finishWritingWithCompletionHandler(&done); }
        rx.recv_timeout(Duration::from_secs(15)).map_err(|_| anyhow!("that took too long, so nothing was saved"))?;
        if permit.cancelled() { return Err(Halt::Cancelled.into()); }
        ensure!(unsafe { self.writer.status() } == AVAssetWriterStatus::Completed, "{}", self.why());
        Ok(())
    }
}
impl Drop for Movie { fn drop(&mut self) { if unsafe { self.writer.status() } == AVAssetWriterStatus::Writing { unsafe { self.writer.cancelWriting() }; } } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_was_black_a_moment_ago_stays_black_once_more() {
        let (a, b) = (Rect { x: 0, y: 0, w: 4, h: 4 }, Rect { x: 9, y: 9, w: 4, h: 4 });
        assert_eq!(Black::Places(vec![a]).and(&Black::Places(vec![a, b])), Black::Places(vec![a, b]));
        assert_eq!(Black::Places(vec![a]).and(&Black::All), Black::All);
        assert_eq!(Black::All.and(&Black::Places(vec![])), Black::All);
    }
    #[test]
    fn only_the_places_go_black() {
        let p = Picture::new(4, 4).unwrap();
        p.pixels(|b, _| b.fill(9)).unwrap();
        let part = Rect { x: 10, y: 10, w: 8, h: 8 };
        let seen = |black| covered(&p, &black, part, (4, 4)).unwrap().pixels(|b, row| (0..16).filter(|i| b[i / 4 * row + i % 4 * 4] == 0).collect::<Vec<_>>()).unwrap();
        assert_eq!(seen(Black::Places(vec![Rect { x: 12, y: 12, w: 2, h: 4 }])), [5, 9]);
        assert_eq!((seen(Black::Places(vec![])).len(), seen(Black::All).len()), (0, 16));
    }
}
