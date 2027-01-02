//! One still picture from the camera. It is open only inside `take`. Pictures stay in memory and are never logged.
use crate::{frames::{Frames, Picture}, shot};
use anyhow::{Context, Result, anyhow, bail, ensure};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{rc::{Retained, autoreleasepool}, runtime::{AnyObject, ProtocolObject}};
use objc2_av_foundation::*;
use objc2_core_video::{kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA};
use objc2_foundation::{NSDictionary, NSNumber, NSString};
use skyfall_core::{Halt, Permit, Screenshot};
use std::{sync::{Arc, atomic::{AtomicBool, Ordering::SeqCst}, mpsc::{RecvTimeoutError, channel}}, time::{Duration, Instant}};

/// Exposure, white balance and focus need about this long after the first picture.
const SETTLE: Duration = Duration::from_millis(1200);
/// The sharpest of this many is kept.
const TRIES: usize = 5;
/// Some cameras take seconds to start.
const LIMIT: Duration = Duration::from_secs(12);
/// For the person to answer the question of macOS, which comes once.
const ANSWER: Duration = Duration::from_secs(60);

pub fn take(max_edge: u32, permit: &Permit) -> Result<Screenshot> {
    let video = unsafe { AVMediaTypeVideo }.context("macOS has no camera access")?;
    ensure!(unsafe { AVCaptureDevice::defaultDeviceWithMediaType(video) }.is_some(), "no camera is connected to this Mac");
    let status = || unsafe { AVCaptureDevice::authorizationStatusForMediaType(video) };
    if status() == AVAuthorizationStatus::NotDetermined {
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(video, &RcBlock::new(|_| {})) };
        let asked = Instant::now();
        while status() == AVAuthorizationStatus::NotDetermined && asked.elapsed() < ANSWER { permit.check()?; std::thread::sleep(Duration::from_millis(100)); }
    }
    ensure!(status() == AVAuthorizationStatus::Authorized, "macOS does not let Skyjet use the camera. Allow it in System Settings, Privacy & Security, Camera");

    // On a thread of its own, because a camera may hang. Whatever happens, that thread closes the camera before it ends.
    let (over, (tx, rx)) = (Arc::<AtomicBool>::default(), channel());
    let closed = over.clone();
    std::thread::Builder::new().name("skyfall-camera".into()).spawn(move || autoreleasepool(|_| { let _ = tx.send(open(&closed).and_then(|(camera, frames)| { let r = sharpest(|| frames.take(), SETTLE, &closed); drop(camera); r }).and_then(|p| encode(&p, max_edge))); }))?;
    let begun = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(r) => return r,
            Err(RecvTimeoutError::Disconnected) => bail!("an internal error stopped the camera"),
            Err(_) if permit.cancelled() => { over.store(true, SeqCst); return Err(Halt::Cancelled.into()); }
            Err(_) if begun.elapsed() > LIMIT => { over.store(true, SeqCst); bail!("the camera did not answer in time"); }
            Err(_) => {}
        }
    }
}

/// Closes the camera when dropped, also after a panic.
struct Camera(Retained<AVCaptureSession>);
impl Drop for Camera { fn drop(&mut self) { unsafe { self.0.stopRunning() }; } }

/// The camera macOS prefers. shortcut: no choice of camera, add one if people with two get the wrong one.
fn open(over: &AtomicBool) -> Result<(Camera, Retained<Frames>)> {
    unsafe {
        let device = AVCaptureDevice::defaultDeviceWithMediaType(AVMediaTypeVideo.context("macOS has no camera access")?).context("no camera is connected to this Mac")?;
        let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device).map_err(|e| anyhow!("the camera could not be opened: {}", e.localizedDescription()))?;
        let (session, output, frames) = (AVCaptureSession::new(), AVCaptureVideoDataOutput::new(), Frames::new());
        ensure!(session.canAddInput(&input), "the camera could not be opened");
        session.addInput(&input);
        // The same string under two names.
        let (key, kind) = (&*std::ptr::from_ref(kCVPixelBufferPixelFormatTypeKey).cast::<NSString>(), NSNumber::new_u32(kCVPixelFormatType_32BGRA));
        output.setVideoSettings(Some(&NSDictionary::<NSString, AnyObject>::from_slices(&[key], &[(*kind).as_ref()])));
        output.setSampleBufferDelegate_queue(Some(ProtocolObject::from_ref(&*frames)), Some(&DispatchQueue::new("app.skyfall.camera", None)));
        ensure!(session.canAddOutput(&output), "the camera gives no pictures");
        session.addOutput(&output);
        if session.canSetSessionPreset(AVCaptureSessionPreset1280x720) { session.setSessionPreset(AVCaptureSessionPreset1280x720); }
        let camera = Camera(session);
        if over.load(SeqCst) { bail!("the camera was closed"); }
        camera.0.startRunning();
        Ok((camera, frames))
    }
}

fn sharpest(mut newest: impl FnMut() -> Option<Picture>, settle: Duration, over: &AtomicBool) -> Result<Picture> {
    let mut next = || loop {
        if over.load(SeqCst) { bail!("the camera was closed"); }
        if let Some(p) = newest() { return Ok(p); }
        std::thread::sleep(Duration::from_millis(5));
    };
    let mut last = next()?;
    let first = Instant::now();
    while first.elapsed() < settle { last = next()?; }
    let mut best = (sharpness(&last)?, last);
    for _ in 1..TRIES {
        let p = next()?;
        let s = sharpness(&p)?;
        if s > best.0 { best = (s, p); }
    }
    Ok(best.1)
}

/// How strongly neighbours differ in green, which carries most of the detail. Motion and missing focus lower it.
fn sharpness(p: &Picture) -> Result<u64> {
    let w = p.size().0;
    p.pixels(|b, row| b.chunks(row).step_by(2).map(|r| { let r = r[..w * 4].as_chunks::<4>().0; r.iter().zip(r.iter().skip(2)).map(|(a, b)| u64::from(a[1].abs_diff(b[1])).pow(2)).sum::<u64>() }).sum())
}

/// shortcut: a camera without 1280 x 720 is shrunk by leaving out pixels; average them if small print suffers.
fn encode(p: &Picture, max_edge: u32) -> Result<Screenshot> {
    let (w, h) = p.size();
    let step = w.max(h).div_ceil(max_edge.max(1) as usize).max(1);
    let bgra = p.pixels(|b, row| b.chunks(row).step_by(step).flat_map(|r| r[..w * 4].as_chunks::<4>().0.iter().step_by(step)).flatten().copied().collect::<Vec<u8>>())?;
    let (w, h) = (w.div_ceil(step), h.div_ceil(step));
    Ok(Screenshot { jpeg: shot::jpeg(&bgra, w, h, 85)?, width: w as u32, height: h as u32, origin: (0, 0), scale: 1.0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn stripes(every: usize) -> Picture {
        let p = Picture::new(64, 48).unwrap();
        p.pixels(|b, row| for (i, px) in b.as_chunks_mut::<4>().0.iter_mut().enumerate() { *px = [if i % (row / 4) / every % 2 == 0 { 0 } else { 200 }; 4]; }).unwrap();
        p
    }
    #[test]
    fn the_sharpest_of_the_settled_pictures_is_kept_and_made_small() {
        let mut n = 0;
        let best = sharpest(|| { n += 1; Some(stripes(if n == 3 { 2 } else { 16 })) }, Duration::ZERO, &AtomicBool::new(false)).unwrap();
        assert_eq!(sharpness(&best).unwrap(), sharpness(&stripes(2)).unwrap());
        assert_eq!(n, TRIES);
        let s = encode(&best, 32).unwrap();
        assert!((s.width, s.height) == (32, 24) && s.jpeg.starts_with(&[0xFF, 0xD8]));
        assert!(sharpest(|| None, Duration::ZERO, &AtomicBool::new(true)).is_err(), "closed");
    }
}
