//! One still picture from the camera, through Media Foundation, which needs no administrator rights.
//! The camera is open only inside `take`. Pictures stay in memory and are never logged.
use crate::{shot, start};
use anyhow::{Result, anyhow, bail, ensure};
use skyfall_core::{Halt, Permit, Screenshot};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc::RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::{E_ACCESSDENIED, ERROR_BUSY, ERROR_NO_SYSTEM_RESOURCES, ERROR_SHARING_VIOLATION},
    Media::MediaFoundation::*,
    System::{Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree}, LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW}},
};
use windows::core::{HRESULT, Interface, w};

/// Exposure, white balance and focus need about this long after the first picture.
const SETTLE: Duration = Duration::from_millis(1200);
/// The sharpest of this many is kept.
const TRIES: usize = 5;
/// Some cameras take seconds to start.
const LIMIT: Duration = Duration::from_secs(12);
const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// Top-down BGRA.
struct Frame { w: usize, h: usize, bgra: Vec<u8> }
trait Source { fn next(&mut self) -> Result<Frame>; }

/// How to close what is open. Closing ends a read that hangs, so whoever waits can do it too.
#[derive(Default)]
struct Slot { close: Option<Box<dyn FnOnce() + Send>>, over: bool }
fn lock(s: &Mutex<Slot>) -> MutexGuard<'_, Slot> { s.lock().unwrap_or_else(PoisonError::into_inner) }
fn close(s: &Mutex<Slot>) {
    let mut s = lock(s);
    s.over = true;
    if let Some(f) = s.close.take() { f(); }
}
/// Closes on every way out, a panic included.
struct Closing(Arc<Mutex<Slot>>);
impl Drop for Closing { fn drop(&mut self) { close(&self.0); } }

pub fn take(max_edge: u32, permit: &Permit) -> Result<Screenshot> {
    let p = permit.clone();
    let frame = supervised(permit, LIMIT, move |slot| sharpest(&mut open(slot)?, SETTLE, &p)).map_err(plain)?;
    shot::encode(frame.w as i32, frame.h as i32, &frame.bgra, max_edge)
}

/// Runs `work` on its own thread and closes the camera when it ends, when it takes too long and when the task is stopped.
fn supervised<T: Send + 'static>(permit: &Permit, limit: Duration, work: impl FnOnce(&Mutex<Slot>) -> Result<T> + Send + 'static) -> Result<T> {
    let slot = Arc::new(Mutex::new(Slot::default()));
    let closing = Closing(slot.clone());
    let begun = Instant::now();
    let result = start(move || work(&closing.0));
    loop {
        match result.recv_timeout(Duration::from_millis(20)) {
            Ok(r) => return r,
            Err(RecvTimeoutError::Disconnected) => bail!("an internal error stopped the camera"),
            Err(RecvTimeoutError::Timeout) if permit.cancelled() => { close(&slot); return Err(Halt::Cancelled.into()); }
            Err(RecvTimeoutError::Timeout) if begun.elapsed() > limit => { close(&slot); bail!("the camera did not answer in time"); }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

fn sharpest(source: &mut impl Source, settle: Duration, permit: &Permit) -> Result<Frame> {
    let mut next = || { if permit.cancelled() { return Err(Halt::Cancelled.into()); } source.next() };
    let mut last = next()?;
    let first = Instant::now();
    while first.elapsed() < settle { last = next()?; }
    let mut best = (sharpness(&last), last);
    for _ in 1..TRIES {
        let f = next()?;
        let s = sharpness(&f);
        if s > best.0 { best = (s, f); }
    }
    Ok(best.1)
}

/// How strongly neighbours differ in green, which carries most of the detail. Motion and missing focus lower it.
fn sharpness(f: &Frame) -> u64 {
    f.bgra.as_chunks::<4>().0.chunks_exact(f.w).step_by(2).map(|row| row.iter().zip(row.iter().skip(2)).map(|(a, b)| u64::from(a[1].abs_diff(b[1])).pow(2)).sum::<u64>()).sum()
}

struct Shared(IMFMediaSource);
// Media sources are free-threaded.
unsafe impl Send for Shared {}
impl Shared { fn shut(self) { let _ = unsafe { self.0.Shutdown() }; } }

/// The first camera Windows lists. shortcut: no choice of camera, add one if people with two get the wrong one.
fn open(slot: &Mutex<Slot>) -> Result<Reader> {
    unsafe {
        ready()?;
        let mut want = None;
        MFCreateAttributes(&mut want, 1)?;
        let want = want.ok_or_else(|| anyhow!("no attributes"))?;
        want.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
        let (mut list, mut n) = (std::ptr::null_mut::<Option<IMFActivate>>(), 0);
        MFEnumDeviceSources(&want, &mut list, &mut n)?;
        let found: Vec<_> = (0..n as usize).filter_map(|i| list.add(i).read()).collect();
        CoTaskMemFree(Some(list.cast()));
        let Some(first) = found.first() else { bail!("no camera is connected to this PC") };
        let camera: IMFMediaSource = first.ActivateObject()?;
        let shared = Shared(camera.clone());
        {
            let mut s = lock(slot);
            if s.over { shared.shut(); bail!("the camera was closed"); }
            s.close = Some(Box::new(move || shared.shut()));
        }
        Reader::new(|a| MFCreateSourceReaderFromMediaSource(&camera, a))
    }
}

/// Media Foundation stays started until Skyfall ends; that alone does not touch the camera.
fn ready() -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        for dll in [w!("mf.dll"), w!("mfplat.dll"), w!("mfreadwrite.dll")] {
            if LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32).is_err() { bail!("this edition of Windows lacks the Media Feature Pack, which the camera needs"); }
        }
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
    }
    Ok(())
}

struct Reader(IMFSourceReader);
impl Reader {
    fn new(make: impl FnOnce(&IMFAttributes) -> windows::core::Result<IMFSourceReader>) -> Result<Self> {
        unsafe {
            let mut a = None;
            MFCreateAttributes(&mut a, 1)?;
            let a = a.ok_or_else(|| anyhow!("no attributes"))?;
            // Converts what cameras deliver (MJPG, NV12, YUY2) to RGB.
            a.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            let reader = make(&a)?;
            let types: Vec<IMFMediaType> = (0..).map_while(|i| reader.GetNativeMediaType(STREAM, i).ok()).collect();
            let sizes: Vec<_> = types.iter().map(|t| {
                let (w, h) = halves(t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0));
                let (n, d) = halves(t.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0));
                // Compressed video starts slowly and smears.
                let video = t.GetGUID(&MF_MT_SUBTYPE).is_ok_and(|s| s == MFVideoFormat_H264 || s == MFVideoFormat_HEVC);
                (w, h, if video { 0 } else { n / d.max(1) })
            }).collect();
            if let Some(i) = best_size(&sizes, 1568) { reader.SetCurrentMediaType(STREAM, None, &types[i])?; }
            let rgb = MFCreateMediaType()?;
            rgb.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            rgb.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(STREAM, None, &rgb)?;
            Ok(Self(reader))
        }
    }
}
/// Media Foundation packs a size, and a fraction, into one number.
fn halves(v: u64) -> (u32, u32) { ((v >> 32) as u32, v as u32) }

/// The smallest that fills the wanted picture, or else the largest; first of all one that is not a slide show.
fn best_size(sizes: &[(u32, u32, u32)], edge: u32) -> Option<usize> {
    (0..sizes.len()).min_by_key(|i| {
        let (w, h, rate) = sizes[*i];
        let (small, area) = (w.max(h) < edge, i64::from(w) * i64::from(h));
        (rate < 10, small, if small { -area } else { area }, std::cmp::Reverse(rate))
    })
}

impl Source for Reader {
    fn next(&mut self) -> Result<Frame> {
        unsafe {
            loop {
                let (mut flags, mut sample) = (0, None);
                self.0.ReadSample(STREAM, 0, None, Some(&mut flags), None, Some(&mut sample))?;
                ensure!(flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 == 0, "the camera stopped");
                // A gap in the stream.
                let Some(sample) = sample else { continue };
                let kind = self.0.GetCurrentMediaType(STREAM)?;
                let (w, h) = halves(kind.GetUINT64(&MF_MT_FRAME_SIZE)?);
                // Without a stride, RGB is bottom-up by convention.
                let stride = kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(-(w as i32 * 4), |s| s as i32);
                return pixels(&sample.ConvertToContiguousBuffer()?, w as usize, h as usize, stride as isize);
            }
        }
    }
}

fn pixels(buffer: &IMFMediaBuffer, w: usize, h: usize, stride: isize) -> Result<Frame> {
    let mut bgra = Vec::with_capacity(w * h * 4);
    unsafe {
        // Knows its own direction and padding.
        if let Ok(flat) = buffer.cast::<IMF2DBuffer>() {
            let (mut top, mut pitch) = (std::ptr::null_mut(), 0);
            flat.Lock2D(&mut top, &mut pitch)?;
            let fits = pitch.unsigned_abs() as usize >= w * 4;
            if fits { for y in 0..h as isize { bgra.extend_from_slice(std::slice::from_raw_parts(top.offset(y * pitch as isize), w * 4)); } }
            flat.Unlock2D()?;
            ensure!(fits, "the camera sent a damaged picture");
        } else {
            let (mut data, mut len) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut len))?;
            let row = stride.unsigned_abs();
            let fits = row >= w * 4 && len as usize >= row * h;
            if fits { for y in 0..h { bgra.extend_from_slice(std::slice::from_raw_parts(data.add(if stride < 0 { h - 1 - y } else { y } * row), w * 4)); } }
            buffer.Unlock()?;
            ensure!(fits, "the camera sent a damaged picture");
        }
    }
    Ok(Frame { w, h, bgra })
}

/// What went wrong, in words the user can do something with.
fn plain(e: anyhow::Error) -> anyhow::Error {
    let Some(w) = e.downcast_ref::<windows::core::Error>() else { return e };
    let busy = [MF_E_HW_MFT_FAILED_START_STREAMING, MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED, HRESULT::from_win32(ERROR_SHARING_VIOLATION.0), HRESULT::from_win32(ERROR_BUSY.0), HRESULT::from_win32(ERROR_NO_SYSTEM_RESOURCES.0)];
    match w.code() {
        E_ACCESSDENIED => anyhow!("Windows does not let apps use the camera. The user can allow it in Windows Settings, Privacy & security, Camera, including \"Let desktop apps access your camera\""),
        c if busy.contains(&c) => anyhow!("another app is using the camera; close it there and ask again"),
        MF_E_NO_CAPTURE_DEVICES_AVAILABLE => anyhow!("no camera is connected to this PC"),
        MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED => anyhow!("the camera was disconnected"),
        _ => anyhow!("the camera did not work: {w}"),
    }
}

/// None of these touch a real camera, except the ignored one.
#[cfg(test)]
mod tests {
    use super::*;
    use skyfall_core::Gate;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

    /// Stripes with this much contrast.
    struct Stripes(Vec<u8>, usize);
    impl Source for Stripes {
        fn next(&mut self) -> Result<Frame> {
            let c = *self.0.get(self.1).ok_or_else(|| anyhow!("asked for too many"))?;
            self.1 += 1;
            Ok(Frame { w: 8, h: 4, bgra: (0..32).flat_map(|i| [if i % 4 < 2 { c } else { 0 }; 4]).collect() })
        }
    }

    #[test]
    fn keeps_the_sharpest_and_stops_at_once() {
        let g = Gate::new();
        let mut s = Stripes(vec![10, 50, 200, 90, 30], 0);
        assert_eq!(sharpest(&mut s, Duration::ZERO, &g.permit()).unwrap().bgra[0], 200);
        let p = g.permit();
        g.cancel_all();
        let mut s = Stripes(vec![1; 9], 0);
        assert!(sharpest(&mut s, Duration::ZERO, &p).err().unwrap().is::<Halt>());
        assert_eq!(s.1, 0);
    }

    #[test]
    fn closes_after_success_errors_panics_a_stop_and_a_hang() {
        let g = Gate::new();
        let closed = Arc::new(AtomicU32::new(0));
        let opened = |slot: &Mutex<Slot>, c: &Arc<AtomicU32>| { let c = c.clone(); lock(slot).close = Some(Box::new(move || { c.fetch_add(1, SeqCst); })); };
        let run = |permit: &Permit, limit, work: fn() -> Result<u8>| { let c = closed.clone(); supervised(permit, limit, move |s| { opened(s, &c); work() }) };
        let long = Duration::from_secs(5);
        let settled = |n| assert!(crate::poll(Duration::from_secs(2), || closed.load(SeqCst) == n), "closed {} times, not {n}", closed.load(SeqCst));
        assert_eq!(run(&g.permit(), long, || Ok(1)).unwrap(), 1);
        settled(1);
        assert!(run(&g.permit(), long, || bail!("broken")).is_err());
        settled(2);
        assert!(run(&g.permit(), long, || panic!("on purpose")).is_err());
        settled(3);
        let hang: fn() -> Result<u8> = || { std::thread::sleep(Duration::from_millis(400)); Ok(1) };
        assert!(run(&g.permit(), Duration::from_millis(60), hang).unwrap_err().to_string().contains("in time"));
        settled(4);
        let (gate, p) = (g.clone(), g.permit());
        std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(60)); gate.cancel_all(); });
        let t = Instant::now();
        assert!(run(&p, long, hang).unwrap_err().is::<Halt>());
        assert!(t.elapsed() < Duration::from_millis(300) && closed.load(SeqCst) == 5, "closed before the read came back");
        std::thread::sleep(Duration::from_millis(500));
        settled(5);
    }

    #[test]
    fn picks_a_size_that_is_large_enough_and_not_a_slide_show() {
        assert_eq!(best_size(&[(640, 480, 30), (1920, 1080, 5), (1920, 1080, 30), (3840, 2160, 30)], 1568), Some(2));
        assert_eq!(best_size(&[(640, 480, 30), (1280, 720, 30), (1920, 1080, 5)], 1568), Some(1));
        assert_eq!(best_size(&[(1280, 720, 5)], 1568), Some(0));
        assert_eq!(best_size(&[], 1568), None);
    }

    #[test]
    fn problems_are_told_in_plain_words() {
        let say = |c: HRESULT| plain(windows::core::Error::from(c).into()).to_string();
        assert!(say(E_ACCESSDENIED).contains("Privacy & security"));
        assert!(say(MF_E_HW_MFT_FAILED_START_STREAMING).contains("another app") && say(HRESULT::from_win32(ERROR_SHARING_VIOLATION.0)).contains("another app"));
        assert!(plain(Halt::Cancelled.into()).is::<Halt>());
    }

    /// An uncompressed video, 64 by 48: white at the top left, black elsewhere.
    fn video(frames: u32) -> Vec<u8> {
        let (w, h) = (64u32, 48u32);
        let nums = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
        let chunk = |id: &[u8], body: &[u8]| [id, &(body.len() as u32).to_le_bytes(), body].concat();
        let list = |id: &[u8], body: &[u8]| chunk(b"LIST", &[id, body].concat());
        let picture: Vec<u8> = (0..h).flat_map(|y| (0..w / 2).flat_map(move |x| { let l = if y < h / 2 && x < w / 4 { 235 } else { 16 }; [l, 128, l, 128] })).collect();
        let size = picture.len() as u32;
        let yuy2 = u32::from_le_bytes(*b"YUY2");
        let head = chunk(b"avih", &nums(&[33_333, size * 30, 0, 0x10, frames, 0, 1, size, w, h, 0, 0, 0, 0]));
        let stream = chunk(b"strh", &[&b"vidsYUY2"[..], &nums(&[0, 0, 0, 1, 30, 0, frames, size, u32::MAX, 0, 0, h << 16 | w])].concat());
        let format = chunk(b"strf", &nums(&[40, w, h, 16 << 16 | 1, yuy2, size, 0, 0, 0, 0]));
        let movie: Vec<u8> = (0..frames).flat_map(|_| chunk(b"00dc", &picture)).collect();
        let index: Vec<u8> = (0..frames).flat_map(|i| [&b"00dc"[..], &nums(&[0x10, 4 + i * (size + 8), size])].concat()).collect();
        chunk(b"RIFF", &[&b"AVI "[..], &list(b"hdrl", &[head, list(b"strl", &[stream, format].concat())].concat()), &list(b"movi", &movie), &chunk(b"idx1", &index)].concat())
    }

    #[test]
    fn reads_a_video_file_the_way_it_reads_a_camera() {
        let file = std::env::temp_dir().join(format!("skyfall-camera-{}.avi", std::process::id()));
        std::fs::write(&file, video(8)).unwrap();
        let url = windows::core::HSTRING::from(file.as_os_str());
        let got = ready().and_then(|()| {
            let mut r = Reader::new(|a| unsafe { MFCreateSourceReaderFromURL(&url, a) })?;
            let f = sharpest(&mut r, Duration::ZERO, &Gate::new().permit())?;
            let end = (0..9).find_map(|_| r.next().err());
            Ok((f, end))
        });
        let _ = std::fs::remove_file(&file);
        let (f, end) = got.unwrap();
        assert!(end.unwrap().to_string().contains("stopped"));
        assert_eq!((f.w, f.h), (64, 48));
        let at = |x: usize, y: usize| f.bgra[(y * 64 + x) * 4 + 1];
        assert!(at(8, 8) > 200 && at(50, 8) < 50 && at(8, 40) < 50, "{} {} {}", at(8, 8), at(50, 8), at(8, 40));
        let s = shot::encode(64, 48, &f.bgra, 32).unwrap();
        assert_eq!((s.width, s.height, &s.jpeg[..2]), (32, 24, &[0xff, 0xd8][..]));
    }

    #[test]
    #[ignore = "switches on the real camera; only for the person in front of it"]
    fn a_picture_from_the_real_camera() {
        // `--ignored` runs every such test, so the wish must be explicit.
        if std::env::var_os("SKYFALL_TEST_CAMERA").is_none() { println!("set SKYFALL_TEST_CAMERA=1 to use the camera"); return; }
        let t = Instant::now();
        let s = take(1568, &Gate::new().permit()).unwrap();
        println!("{} x {} pixels, {} KB, {:?}", s.width, s.height, s.jpeg.len() / 1024, t.elapsed());
        assert!(s.width.max(s.height) <= 1568);
    }
}
