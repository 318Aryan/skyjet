//! Stills and recordings kept as files. The pictures come from `shot`, so what is black there is black here.
use crate::{capture::Live, guard::Guard, shot::{self, Canvas}, win};
use anyhow::{Context, Result, bail, ensure};
use skyfall_core::{Halt, Outcome, Permit, Rect, ShotTarget, guard::Sight};
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::{Arc, atomic::{AtomicBool, Ordering::SeqCst}, mpsc::RecvTimeoutError},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::GENERIC_WRITE,
    Graphics::{Gdi::{BitBlt, SRCCOPY}, Imaging::*},
    Media::MediaFoundation::*,
    System::{Com::{CLSCTX_INPROC_SERVER, CoCreateInstance}, SystemInformation::GetLocalTime},
    UI::{Shell::{FOLDERID_Pictures, FOLDERID_Videos}, WindowsAndMessaging::IsWindow},
};
use windows::core::HSTRING;

const FPS: u32 = 30;
/// In the unit of Media Foundation, 100 ns.
const SECOND: i64 = 10_000_000;

/// `fields` are places on the desktop that are black in a still picture. A recording looks for them itself.
pub fn keep(target: ShotTarget, area: Option<Rect>, seconds: u32, excluded: &[String], fields: Vec<Rect>, permit: &Permit) -> Result<Outcome> {
    let folder = crate::files::known(if seconds == 0 { &FOLDERID_Pictures } else { &FOLDERID_Videos })?.join("Skyfall");
    let (path, length, hidden) = keep_in(&folder, target, area, seconds, excluded, fields, permit)?;
    let path = path.display();
    let hidden = hidden.map_or(String::new(), |why| format!(". It is black while {why} was in sight"));
    Ok(Outcome { verified: true, detail: if seconds == 0 { format!("Saved the picture as {path}") } else { format!("Saved a recording of {length:.1} s as {path}{hidden}") }, data: serde_json::json!({"path": path.to_string()}) })
}

/// The new file, how many seconds it lasts, and why some of it is black.
fn keep_in(folder: &Path, target: ShotTarget, area: Option<Rect>, seconds: u32, excluded: &[String], fields: Vec<Rect>, permit: &Permit) -> Result<(PathBuf, f32, Option<&'static str>)> {
    std::fs::create_dir_all(folder).with_context(|| format!("could not create {}", folder.display()))?;
    let left = Arc::new(AtomicBool::new(false));
    let (folder, excluded, stopped, alone) = (folder.to_owned(), excluded.to_vec(), permit.clone(), left.clone());
    let result = crate::start(move || {
        let mut from = Source::new(target, area, excluded, fields)?;
        let (w, h) = (from.part.w, from.part.h);
        let stopped = || stopped.cancelled() || alone.load(SeqCst);
        if seconds > 0 {
            // For a single picture the old way is quicker.
            from.quicken();
            let guard = Guard::new(target, from.excluded.clone(), None);
            // Reading what is on the screen takes a moment.
            crate::poll(Duration::from_secs(3), || stopped() || guard.check(&mut guard.look()) != Sight::Wait);
            from.guard = Some((guard, Canvas::new(w, h)?));
        }
        make(&folder, w, h, seconds, &mut |to| from.copy(to), &stopped).map(|(path, length)| (path, length, from.hidden))
    });
    let late = Instant::now() + Duration::from_secs(u64::from(seconds) + 15);
    loop {
        match result.recv_timeout(Duration::from_millis(20)) {
            Ok(r) => return r,
            Err(RecvTimeoutError::Disconnected) => bail!("an internal error stopped the recording"),
            // The file goes before the task is told, unless an app keeps Windows from answering.
            Err(_) if permit.cancelled() => { let _ = result.recv_timeout(Duration::from_secs(2)); return Err(Halt::Cancelled.into()) }
            Err(_) if Instant::now() > late => { left.store(true, SeqCst); bail!("that took too long, so nothing was saved") }
            Err(_) => {}
        }
    }
}

/// `part` is on the desktop for a monitor, and relative to the visible window for a window, which may move.
struct Source { target: ShotTarget, part: Rect, excluded: Vec<String>, fields: Vec<Rect>, private: Vec<(Instant, Rect)>, /** With room for a picture that is not sure to be shown. */ guard: Option<(Guard, Canvas)>, hidden: Option<&'static str>, /** The quick way to get pictures, if there is one, and whether the first came. */ live: Option<Live>, begun: bool }

impl Source {
    fn new(target: ShotTarget, area: Option<Rect>, excluded: Vec<String>, fields: Vec<Rect>) -> Result<Self> {
        let whole = match target {
            ShotTarget::Monitor { index } => shot::monitor_rect(index)?,
            ShotTarget::Window { hwnd } => shot::copy_window(win::hwnd(hwnd), &excluded)?.3,
        };
        let mut part = area.map_or(Some(whole), |a| overlap(a, whole)).context("that area is not in the window or screen")?;
        if let ShotTarget::Window { .. } = target { (part.x, part.y) = (part.x - whole.x, part.y - whole.y); }
        Ok(Self { target, part, excluded, fields, private: vec![], guard: None, hidden: None, live: None, begun: false })
    }
    fn quicken(&mut self) {
        let black = self.excluded.clone();
        self.live = Live::start(self.target, move || Some(black.clone())).inspect_err(|e| tracing::debug!("recording the old way: {e:#}")).ok();
    }
    /// False once the window is closed. Black while something secret is in sight, and the last picture stays while a window has not been read yet.
    /// shortcut: a page that turns into a sign-in page is in the file until it has been read, some 0.1 to 0.3 s; hold frames back if that matters.
    fn copy(&mut self, to: &mut Canvas) -> Result<bool> {
        let Some((guard, mut spare)) = self.guard.take() else { return self.grab(to) };
        let mut look = guard.look();
        let there = self.grab(&mut spare);
        let sight = guard.check(&mut look);
        match (&there, sight) {
            (Ok(true), Sight::Pause(why)) => { self.hidden = Some(why); to.black(Rect { x: 0, y: 0, w: to.w, h: to.h }); }
            // What is private is black in it already.
            (Ok(true), Sight::Show | Sight::Black(_)) => { let _ = unsafe { BitBlt(to.dc, 0, 0, to.w, to.h, Some(spare.dc), 0, 0, SRCCOPY) }; }
            _ => {}
        }
        self.guard = Some((guard, spare));
        there
    }
    fn grab(&mut self, to: &mut Canvas) -> Result<bool> {
        if let Some(live) = &self.live {
            let picture = live.next(if self.begun { Duration::ZERO } else { Duration::from_secs(1) });
            let copied = picture.and_then(|f| f.map(|f| {
                let (x, y) = if let ShotTarget::Monitor { .. } = self.target { (f.area.x, f.area.y) } else { (0, 0) };
                f.copy(self.part.x - x, self.part.y - y, to)
            }).transpose());
            match copied {
                Ok(Some(())) => { self.begun = true; return Ok(true) }
                // Nothing changed, so the picture from before is still right.
                Ok(None) if self.begun => return Ok(true),
                r => { tracing::debug!("recording goes on the old way: {:?}", r.err()); self.live = None; }
            }
        }
        match self.target {
            ShotTarget::Monitor { .. } => {
                shot::copy_screen(to, Rect { w: to.w, h: to.h, ..self.part }, &self.excluded, &mut self.private)?;
                to.black_out(&self.fields, self.part.x, self.part.y);
            }
            ShotTarget::Window { hwnd } => {
                if !unsafe { IsWindow(Some(win::hwnd(hwnd))) }.as_bool() { return Ok(false); }
                let (full, x, y, area) = shot::copy_window(win::hwnd(hwnd), &self.excluded)?;
                full.black_out(&self.fields, area.x - x, area.y - y);
                // The window may be smaller than it was.
                to.black(Rect { x: 0, y: 0, w: to.w, h: to.h });
                unsafe { BitBlt(to.dc, 0, 0, to.w, to.h, Some(full.dc), x + self.part.x, y + self.part.y, SRCCOPY) }?;
            }
        }
        Ok(true)
    }
}

pub(crate) fn overlap(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let r = Rect { x, y, w: a.x.saturating_add(a.w).min(b.x + b.w) - x, h: a.y.saturating_add(a.h).min(b.y + b.h) - y };
    (r.w > 0 && r.h > 0).then_some(r)
}

type Copy<'a> = &'a mut dyn FnMut(&mut Canvas) -> Result<bool>;

/// Leaves a file only if all of it worked and nobody stopped it.
fn make(folder: &Path, w: i32, h: i32, seconds: u32, copy: Copy, stopped: &dyn Fn() -> bool) -> Result<(PathBuf, f32)> {
    // Video is stored in blocks of 2 x 2 pixels.
    let (w, h) = if seconds == 0 { (w, h) } else { (w & !1, h & !1) };
    ensure!(seconds == 0 || w >= 64 && h >= 64, "that is too small to record");
    ensure!(seconds == 0 || w.max(h) <= 4096 && w.min(h) <= 2304, "that is larger than the 4096 x 2304 pixels Windows can record; choose a window or an area");
    let mut picture = Canvas::new(w, h)?;
    ensure!(copy(&mut picture)?, "that window no longer exists");
    if stopped() { return Err(Halt::Cancelled.into()); }
    let path = reserve(folder, if seconds == 0 { "Screenshot" } else { "Recording" }, if seconds == 0 { "png" } else { "mp4" })?;
    let made = if seconds == 0 { still(&path, &picture).map(|()| 0) } else { film(&path, &mut picture, seconds, copy, stopped) };
    match made {
        Ok(frames) => Ok((path, frames as f32 / FPS as f32)),
        Err(e) => {
            // Windows may still be letting go of the file.
            if !crate::poll(Duration::from_secs(2), || std::fs::remove_file(&path).is_ok()) { tracing::warn!("an unfinished recording could not be deleted"); }
            Err(e)
        }
    }
}

/// A new empty file with the date and time in its name.
fn reserve(folder: &Path, what: &str, ending: &str) -> Result<PathBuf> {
    let t = unsafe { GetLocalTime() };
    let name = format!("{what} {}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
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

fn still(path: &Path, picture: &Canvas) -> Result<()> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let file = wic.CreateStream()?;
        file.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
        let png = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        png.Initialize(&file, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        png.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.context("no picture")?;
        frame.Initialize(None)?;
        let (w, h) = (picture.w as u32, picture.h as u32);
        frame.WriteSource(&wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGR, w * 4, picture.pixels())?, std::ptr::null())?;
        frame.Commit()?;
        Ok(png.Commit()?)
    }
}

struct MediaFoundation;
impl Drop for MediaFoundation { fn drop(&mut self) { let _ = unsafe { MFShutdown() }; } }

/// Records until the time is up or the window closes, starting with `picture`. Returns the length in frames.
fn film(path: &Path, picture: &mut Canvas, seconds: u32, copy: Copy, stopped: &dyn Fn() -> bool) -> Result<u32> {
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }?;
    let _started = MediaFoundation;
    let movie = Movie::new(path, picture.w, picture.h)?;
    let (start, all) = (Instant::now(), seconds * FPS);
    let mut frame = 0;
    let length = loop {
        movie.add(picture, frame)?;
        // Frames that come too late are left out; the one before stays longer.
        let next = (frame + 1).max((start.elapsed().as_secs_f64() * f64::from(FPS)) as u32);
        if next >= all {
            if frame + 1 < all { movie.add(picture, all - 1)?; }
            break all;
        }
        let due = start + Duration::from_secs(1) * next / FPS;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        if stopped() { return Err(Halt::Cancelled.into()); }
        match copy(picture) {
            Ok(true) => {}
            Ok(false) => break next,
            // Minimized, not responding or the PC is locked: the last picture stays.
            Err(e) => tracing::debug!("recording: {e:#}"),
        }
        frame = next;
    };
    unsafe { movie.writer.Finalize() }.context("Windows could not finish the recording")?;
    if stopped() { return Err(Halt::Cancelled.into()); }
    Ok(length)
}

struct Movie { writer: IMFSinkWriter, stream: u32 }

impl Movie {
    fn new(path: &Path, w: i32, h: i32) -> Result<Self> {
        let pair = |a: u32, b: u32| u64::from(a) << 32 | u64::from(b);
        unsafe {
            let kind = |format| -> Result<IMFMediaType> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, &format)?;
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w as u32, h as u32))?;
                t.SetUINT64(&MF_MT_FRAME_RATE, pair(FPS, 1))?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                Ok(t)
            };
            let mut how = None;
            MFCreateAttributes(&mut how, 1)?;
            let how = how.context("no attributes")?;
            // The graphics chip encodes with a fraction of the work.
            how.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &how)?;
            let (to, from) = (kind(MFVideoFormat_H264)?, kind(MFVideoFormat_RGB32)?);
            // A minute of a full HD screen stays below the 25 MB that mail services take.
            to.SetUINT32(&MF_MT_AVG_BITRATE, ((w * h) as u32 * 3 / 2).max(500_000))?;
            from.SetUINT32(&MF_MT_DEFAULT_STRIDE, w as u32 * 4)?;
            let stream = writer.AddStream(&to)?;
            writer.SetInputMediaType(stream, &from, None)?;
            writer.BeginWriting()?;
            Ok(Self { writer, stream })
        }
    }

    fn add(&self, picture: &Canvas, frame: u32) -> Result<()> {
        let pixels = picture.pixels();
        let at = |frame: u32| i64::from(frame) * SECOND / i64::from(FPS);
        unsafe {
            let buffer = MFCreateMemoryBuffer(pixels.len() as u32)?;
            let mut to = std::ptr::null_mut();
            buffer.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), to, pixels.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(pixels.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(at(frame))?;
            sample.SetSampleDuration(at(frame + 1) - at(frame))?;
            Ok(self.writer.WriteSample(self.stream, &sample)?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skyfall_core::Gate;
    use windows::{
        Win32::{
            Foundation::{COLORREF, FILETIME, HWND},
            Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, GetDC, ReleaseDC},
            System::{Com::CoIncrementMTAUsage, Threading::{GetCurrentProcess, GetProcessTimes}},
            UI::{Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO}, WindowsAndMessaging::*},
        },
        core::w,
    };

    const RED: COLORREF = COLORREF(0x0000FF);
    const BLUE: COLORREF = COLORREF(0xFF0000);

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Self {
            unsafe { CoIncrementMTAUsage() }.unwrap();
            let d = std::env::temp_dir().join(format!("skyfall-record-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
        fn files(&self) -> usize { std::fs::read_dir(&self.0).unwrap().count() }
    }
    impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    fn paint(dc: windows::Win32::Graphics::Gdi::HDC, w: i32, h: i32, color: COLORREF) {
        unsafe {
            let brush = CreateSolidBrush(color);
            FillRect(dc, &windows::Win32::Foundation::RECT { left: 0, top: 0, right: w, bottom: h }, brush);
            let _ = DeleteObject(brush.into());
        }
    }

    struct Film { size: (u32, u32), frames: u32, seconds: f64, pictures: Vec<Vec<u8>> }
    /// Plays a file; keeps only the first and the last picture, as BGRX.
    fn play(path: &Path) -> Film {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_LITE).unwrap();
            let _started = MediaFoundation;
            let mut how = None;
            MFCreateAttributes(&mut how, 1).unwrap();
            let how = how.unwrap();
            how.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).unwrap();
            let r = MFCreateSourceReaderFromURL(&HSTRING::from(path), &how).unwrap();
            let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            let t = MFCreateMediaType().unwrap();
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
            t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).unwrap();
            r.SetCurrentMediaType(video, None, &t).unwrap();
            let size = r.GetCurrentMediaType(video).unwrap().GetUINT64(&MF_MT_FRAME_SIZE).unwrap();
            assert!(r.GetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32).is_err(), "it has sound");
            let mut f = Film { size: ((size >> 32) as u32, size as u32), frames: 0, seconds: 0.0, pictures: vec![] };
            loop {
                let (mut flags, mut at, mut sample) = (0, 0, None);
                r.ReadSample(video, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample)).unwrap();
                if let Some(s) = sample {
                    let b = s.ConvertToContiguousBuffer().unwrap();
                    let (mut p, mut n) = (std::ptr::null_mut(), 0);
                    b.Lock(&mut p, None, Some(&mut n)).unwrap();
                    f.pictures.truncate(1);
                    f.pictures.push(std::slice::from_raw_parts(p, n as usize).to_vec());
                    b.Unlock().unwrap();
                    f.frames += 1;
                    f.seconds = (at + s.GetSampleDuration().unwrap()) as f64 / SECOND as f64;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 { return f; }
            }
        }
    }
    /// The colour at a place, as red, green and blue.
    fn at(picture: &[u8], width: u32, x: u32, y: u32) -> [u8; 3] { let i = ((y * width + x) * 4) as usize; [picture[i + 2], picture[i + 1], picture[i]] }
    fn close(a: [u8; 3], b: [u8; 3]) -> bool { a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 30) }

    fn processor() -> Duration {
        let (mut a, mut b, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut kernel, &mut user) }.unwrap();
        let t = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime)) * 100;
        Duration::from_nanos(t(kernel) + t(user))
    }

    #[test]
    fn a_recording_has_its_length_size_and_pictures() {
        let d = Dir::new("film");
        let mut n = 0;
        let (path, length) = make(&d.0, 641, 361, 1, &mut |c| { n += 1; paint(c.dc, c.w, c.h, if n < 15 { RED } else { BLUE }); Ok(true) }, &|| false).unwrap();
        let f = play(&path);
        assert_eq!((length, f.size), (1.0, (640, 360)));
        assert!((f.seconds - 1.0).abs() < 0.04, "{} s", f.seconds);
        assert!((25..=30).contains(&f.frames) && f.frames >= n - 1, "{} frames of {n}", f.frames);
        assert!(close(at(&f.pictures[0], 640, 320, 180), [255, 0, 0]) && close(at(&f.pictures[1], 640, 320, 180), [0, 0, 255]), "{:?} {:?}", at(&f.pictures[0], 640, 320, 180), at(&f.pictures[1], 640, 320, 180));
        assert!(path.file_name().unwrap().to_str().unwrap().starts_with("Recording 20"));
    }

    /// From a real window, which nobody sees.
    #[test]
    fn a_window_is_recorded_as_it_changes() {
        use crate::capture::tests::{BLUE, Hidden, RED};
        let (d, w) = (Dir::new("window"), Hidden::new(640, 400));
        w.send(WM_APP, RED);
        std::thread::sleep(Duration::from_millis(300));
        let mut from = Source::new(w.target(), Some(Rect { x: 0, y: 0, w: 1 << 20, h: 1 << 20 }), vec!["keepass".into()], vec![]).unwrap();
        from.quicken();
        let mut n = 0;
        let (path, _) = make(&d.0, 640, 400, 1, &mut |c| { n += 1; if n == 12 { w.send(WM_APP, BLUE); } from.copy(c) }, &|| false).unwrap();
        let f = play(&path);
        let mid = |p: &[u8]| at(p, 640, 320, 200);
        assert!(close(mid(&f.pictures[0]), [255, 0, 0]) && close(mid(&f.pictures[1]), [0, 0, 255]), "{:?} {:?}", mid(&f.pictures[0]), mid(&f.pictures[1]));
        // A closed window ends the recording.
        let id = win::hwnd(w.0);
        drop(w);
        assert!(crate::poll(Duration::from_secs(2), || !unsafe { IsWindow(Some(id)) }.as_bool()));
        assert!((0..50).any(|_| { std::thread::sleep(Duration::from_millis(20)); !from.copy(&mut Canvas::new(640, 400).unwrap()).unwrap() }));
    }

    #[test]
    #[ignore = "measures the old way (OLD=1) or the new one with a window nobody sees"]
    fn recording_load() {
        use crate::capture::tests::{Hidden, cpu};
        let (d, w, old) = (Dir::new("compare"), Hidden::new(1920, 1080), std::env::var_os("OLD").is_some());
        std::thread::sleep(Duration::from_millis(300));
        let end = Instant::now() + Duration::from_secs(8);
        std::thread::scope(|s| {
            let w = &w;
            s.spawn(move || for c in 0.. { if Instant::now() > end { break; } w.send(WM_APP, c * 3 % 256); std::thread::sleep(Duration::from_millis(15)); });
            std::thread::sleep(Duration::from_millis(500));
            let mut from = Source::new(w.target(), None, vec!["keepass".into()], vec![]).unwrap();
            if !old { from.quicken(); }
            let (t, before, mut took) = (Instant::now(), cpu(), vec![]);
            let (p, _) = make(&d.0, 1920, 1080, 6, &mut |c| { let t = Instant::now(); let r = from.copy(c); took.push(t.elapsed().as_secs_f64() * 1000.0); r }, &|| false).unwrap();
            let used = (cpu() - before).as_secs_f64() / t.elapsed().as_secs_f64() * 100.0;
            took.sort_by(f64::total_cmp);
            println!("old {old}, live at the end {}: {used:.0} % of one thread, {:.1} frames a second, a picture took {:.1} ms (P50), {:.1} ms (P95)", from.live.is_some(), f64::from(play(&p).frames) / 6.0, took[took.len() / 2], took[took.len() * 95 / 100]);
        });
    }

    #[test]
    fn a_stopped_recording_deletes_only_its_own_file() {
        let d = Dir::new("stop");
        std::fs::write(d.0.join("mine.mp4"), "x").unwrap();
        let n = std::cell::Cell::new(0);
        let r = make(&d.0, 320, 240, 5, &mut |_| { n.set(n.get() + 1); Ok(true) }, &|| n.get() > 5);
        assert!(r.unwrap_err().is::<Halt>());
        assert_eq!((d.files(), std::fs::read(d.0.join("mine.mp4")).unwrap()), (1, b"x".to_vec()));
        // A window that closes ends the recording, which is kept.
        let mut n = 0;
        let (path, length) = make(&d.0, 320, 240, 5, &mut |_| { n += 1; Ok(n < 16) }, &|| false).unwrap();
        assert!((0.4..0.8).contains(&length) && (play(&path).seconds - f64::from(length)).abs() < 0.04, "{length}");
    }

    #[test]
    fn a_still_is_a_png_and_never_replaces_a_file() {
        let d = Dir::new("still");
        let shoot = |color| make(&d.0, 33, 21, 0, &mut |c| { paint(c.dc, c.w, c.h, color); Ok(true) }, &|| false).unwrap().0;
        let (a, b, c) = (shoot(RED), shoot(BLUE), shoot(BLUE));
        assert!(a != b && b != c && a != c && d.files() == 3);
        let read = |p: &Path| unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let f = wic.CreateDecoderFromFilename(&HSTRING::from(p), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand).unwrap().GetFrame(0).unwrap();
            let (mut w, mut h) = (0, 0);
            f.GetSize(&mut w, &mut h).unwrap();
            let mut px = vec![0; (w * h * 4) as usize];
            WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGR, &f).unwrap().CopyPixels(std::ptr::null(), w * 4, &mut px).unwrap();
            ((w, h), at(&px, w, 32, 20))
        };
        assert_eq!((read(&a), read(&b)), (((33, 21), [255, 0, 0]), ((33, 21), [0, 0, 255])));
        assert!(std::fs::read(&a).unwrap().starts_with(b"\x89PNG"));
    }

    #[test]
    #[ignore = "measures the processor load of storing a full HD video, without looking at the screen"]
    fn encoder_load() {
        let d = Dir::new("load");
        let (t, before, mut n) = (Instant::now(), processor(), 0);
        let (p, _) = make(&d.0, 1920, 1080, 5, &mut |c| { n += 1; c.black(Rect { x: 0, y: 0, w: c.w, h: c.h }); paint(c.dc, 40 + n * 5, 900, RED); Ok(true) }, &|| false).unwrap();
        println!("{n} pictures in {:?}, {:.0} % of one processor thread, {} KB", t.elapsed(), (processor() - before).as_secs_f64() / t.elapsed().as_secs_f64() * 100.0, std::fs::metadata(&p).unwrap().len() / 1024);
        assert!(play(&p).frames >= 140);
    }

    #[test]
    fn an_area_is_cut_to_what_is_there() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        assert_eq!(overlap(r(-10, 5, 30, 100), r(0, 0, 50, 50)), Some(r(0, 5, 20, 45)));
        assert_eq!((overlap(r(50, 0, 9, 9), r(0, 0, 50, 50)), overlap(r(1, 1, i32::MAX, 5), r(0, 0, 50, 50))), (None, Some(r(1, 1, 49, 5))));
    }

    struct Opened(std::process::Child);
    impl Drop for Opened { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }

    fn last_input() -> u32 {
        let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        assert!(unsafe { GetLastInputInfo(&mut i) }.as_bool());
        i.dwTime
    }

    /// A window of this test's own in front of everything.
    struct Shown(HWND);
    impl Shown {
        fn new(r: Rect) -> Self {
            let h = unsafe { CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!("skyfall-record"), WS_POPUP | WS_VISIBLE, r.x, r.y, r.w, r.h, None, None, None, None) }.unwrap();
            Self(h)
        }
        fn fill(&self, color: COLORREF) {
            let r = win::raw_rect(self.0);
            unsafe {
                let dc = GetDC(Some(self.0));
                paint(dc, r.w, r.h, color);
                ReleaseDC(Some(self.0), dc);
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); }
            }
        }
    }
    impl Drop for Shown { fn drop(&mut self) { let _ = unsafe { DestroyWindow(self.0) }; } }

    /// Covers the primary monitor with its own window, so nothing of the user's is ever recorded.
    #[test]
    #[ignore = "covers the screen for some seconds"]
    fn live_recording() {
        crate::set_dpi_aware();
        let d = Dir::new("live");
        let gate = Gate::new();
        let m = shot::monitors().into_iter().find(|m| m.primary).unwrap();
        let mine = Shown::new(m.rect);
        mine.fill(RED);
        std::thread::sleep(Duration::from_millis(500));
        let away = last_input();
        // The window belongs to this thread, so recordings run on another one while it goes on painting.
        let record = |what: &str, target, area, seconds, excluded: Vec<String>, each: &mut dyn FnMut(Duration)| {
            let (dir, permit) = (d.0.clone(), gate.permit());
            let (t, before) = (Instant::now(), processor());
            let job = std::thread::spawn(move || keep_in(&dir, target, area, seconds, &excluded, vec![], &permit).map(|r| (r.0, r.1)));
            while !job.is_finished() {
                // Nothing may be recorded any more once the cover goes.
                if last_input() != away { gate.cancel_all(); let _ = job.join(); panic!("the person is back at the computer"); }
                each(t.elapsed());
                mine.fill(if t.elapsed().as_secs_f32() < seconds as f32 * 0.5 { RED } else { BLUE });
                std::thread::sleep(Duration::from_millis(15));
            }
            let used = processor() - before;
            let r = job.join().unwrap();
            if let Ok((p, length)) = &r && seconds > 0 {
                let f = play(p);
                println!("{what}: {length} s, {:?}, {} frames ({:.1} a second), {:.0} % of one processor thread, {} KB", f.size, f.frames, f64::from(f.frames) / f.seconds, used.as_secs_f64() / t.elapsed().as_secs_f64() * 100.0, std::fs::metadata(p).unwrap().len() / 1024);
                let mid = |p: &[u8]| at(p, f.size.0, f.size.0 / 2, f.size.1 / 2);
                println!("  first {:?}, last {:?}", mid(&f.pictures[0]), mid(&f.pictures[1]));
            }
            r
        };
        let mut nothing = |_: Duration| {};
        let (window, screen) = (ShotTarget::Window { hwnd: win::id(mine.0) }, ShotTarget::Monitor { index: m.index });
        let w = record("window", window, None, 5, vec!["keepass".into()], &mut nothing).unwrap().0;
        let s = record("screen", screen, None, 5, vec!["keepass".into()], &mut nothing).unwrap().0;
        for (p, painted) in [(w, false), (s, true)] {
            let f = play(&p);
            assert!((f.seconds - 5.0).abs() < 0.05 && f.frames >= 125, "{} frames in {} s", f.frames, f.seconds);
            let mid = |p: &[u8]| at(p, f.size.0, f.size.0 / 2, f.size.1 / 2);
            // Asked for its content, this simple window paints itself afresh without the colour, unlike a real app.
            assert!(!painted || close(mid(&f.pictures[0]), [255, 0, 0]) && close(mid(&f.pictures[1]), [0, 0, 255]));
        }
        // A part of the screen, and a private app that opens in front of it half way.
        let part = Rect { x: m.rect.x + 200, y: m.rect.y + 200, w: 640, h: 480 };
        let mut other = None::<Opened>;
        let p = record("private app", screen, Some(part), 5, vec!["charmap".into()], &mut |t| {
            if t.as_secs() >= 2 && other.is_none() { other = Some(Opened(std::process::Command::new("charmap.exe").spawn().unwrap())); }
            // In front of this window and inside the part.
            for h in win::top_level().into_iter().filter(|h| win::shown(*h) && other.as_ref().is_some_and(|c| win::pid_of(*h) == c.0.id())) {
                let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), part.x + 50, part.y + 50, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
            }
        }).map(|r| r.0);
        drop(other);
        let f = play(&p.unwrap());
        assert_eq!(f.size, (640, 480));
        assert!(close(at(&f.pictures[0], 640, 100, 100), [255, 0, 0]), "nothing private there yet");
        assert!(close(at(&f.pictures[1], 640, 100, 100), [0, 0, 0]), "the private window is black: {:?}", at(&f.pictures[1], 640, 100, 100));
        assert!(close(at(&f.pictures[1], 640, 10, 10), [0, 0, 255]), "only the private window is black");
        // Stopping.
        let before = d.files();
        let mut stopped = None;
        let r = record("stopped", screen, None, 20, vec![], &mut |t| if t.as_secs() >= 1 && stopped.is_none() { gate.cancel_all(); stopped = Some(Instant::now()); });
        println!("stopped after {:?}", stopped.unwrap().elapsed());
        assert!(r.unwrap_err().is::<Halt>() && stopped.unwrap().elapsed() < Duration::from_millis(500) && d.files() == before);
    }
}
