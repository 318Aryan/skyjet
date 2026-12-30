//! Live pictures of a monitor or a window with Windows.Graphics.Capture. They stay on the graphics chip until somebody reads one.
//! What is private is black in a frame before anyone can get hold of it; the picture with it never leaves the worker.
use crate::{record::overlap, shot::{self, Canvas}, win};
use anyhow::{Context, Result, anyhow, bail, ensure};
use skyfall_core::{Rect, Screenshot, ShotTarget};
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc::{Receiver, SyncSender, sync_channel}},
    time::{Duration, Instant},
};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{Capture::*, DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat}, SizeInt32},
    Security::Authorization::AppCapabilityAccess::{AppCapability, AppCapabilityAccessStatus},
    Win32::{
        Foundation::{HMODULE, RECT},
        Graphics::{
            Direct2D::{Common::D2D_RECT_F, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1CreateDevice, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, ID2D1DeviceContext},
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC}, IDXGIDevice, IDXGISurface},
            Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect},
        },
        System::{Performance::{QueryPerformanceCounter, QueryPerformanceFrequency}, WinRT::{Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess}, Graphics::Capture::IGraphicsCaptureItemInterop}},
        UI::WindowsAndMessaging::{IsWindow, IsWindowVisible},
    },
    core::Interface,
};

/// Asked again this often while frames may not be shown or cannot be had.
const RETRY: Duration = Duration::from_millis(250);
/// Older than this, a frame may show a private window that has closed again since, so nobody would know to make it black.
const STALE: Duration = Duration::from_millis(250);
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(PoisonError::into_inner) }

/// Says before each frame whether it may be shown, and which apps (lower-case names) must be black in it.
pub type Check = Box<dyn FnMut() -> Option<Vec<String>> + Send>;

struct Gpu { device: ID3D11Device, winrt: IDirect3DDevice, draw: Mutex<Draw>, #[cfg(test)] broken: std::sync::atomic::AtomicBool }
struct Draw { context: ID3D11DeviceContext1, scale: ID2D1DeviceContext }
// Direct3D devices and textures are free-threaded. The contexts are not, which the lock sees to.
unsafe impl Send for Gpu {}
unsafe impl Sync for Gpu {}

impl Gpu {
    fn new() -> Result<Self> {
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
            let (device, context) = (device.context("no graphics device")?, context.context("no graphics context")?);
            // Windows works with it on threads of its own.
            let _ = context.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            let dxgi: IDXGIDevice = device.cast()?;
            let scale = D2D1CreateDevice(&dxgi, None)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            Ok(Self { winrt: CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?, device, draw: Mutex::new(Draw { context: context.cast()?, scale }), #[cfg(test)] broken: Default::default() })
        }
    }
    fn texture(&self, w: i32, h: i32, staging: bool) -> Result<ID3D11Texture2D> {
        let (usage, bind, cpu) = if staging { (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0) } else { (D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0, 0) };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w as u32, Height: h as u32, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: usage, BindFlags: bind as u32, CPUAccessFlags: cpu as u32, MiscFlags: 0,
        };
        let mut t = None;
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut t)) }?;
        t.context("no texture")
    }
    fn sheet(&self, w: i32, h: i32) -> Result<Sheet> {
        let (texture, mut view) = (self.texture(w, h, false)?, None);
        unsafe { self.device.CreateRenderTargetView(&texture, None, Some(&mut view)) }?;
        Ok(Sheet { texture, view: view.context("no view")?, w, h })
    }
    fn lost(&self) -> bool {
        #[cfg(test)]
        if self.broken.load(std::sync::atomic::Ordering::SeqCst) { return true; }
        unsafe { self.device.GetDeviceRemovedReason() }.is_err()
    }
}

/// A picture on the graphics chip.
struct Sheet { texture: ID3D11Texture2D, view: ID3D11RenderTargetView, w: i32, h: i32 }
unsafe impl Send for Sheet {}
unsafe impl Sync for Sheet {}

impl Sheet {
    /// Takes over `from`, black where `black` says so (all of it if None).
    fn fill(&self, gpu: &Gpu, from: &ID3D11Texture2D, black: Option<&[Rect]>) {
        let d = lock(&gpu.draw);
        unsafe {
            let Some(black) = black else { return d.context.ClearRenderTargetView(&self.view, &BLACK) };
            // A frame can be larger than what is on it.
            let part = D3D11_BOX { left: 0, top: 0, front: 0, right: self.w as u32, bottom: self.h as u32, back: 1 };
            d.context.CopySubresourceRegion(&self.texture, 0, 0, 0, 0, from, 0, Some(&part));
            let black: Vec<RECT> = black.iter().map(|r| RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }).collect();
            if !black.is_empty() { d.context.ClearView(&self.view, &BLACK, Some(&black)); }
        }
    }
}

#[derive(Clone)]
pub struct Frame {
    gpu: Arc<Gpu>,
    sheet: Arc<Sheet>,
    /// When Windows put this picture together.
    pub at: Instant,
    /// What it shows, on the desktop.
    pub area: Rect,
    /// Where it differs from the frame handed out before, on the desktop. All of `area` where Windows cannot tell.
    pub changed: Vec<Rect>,
}

impl Frame {
    /// Reads the part `from`, in pixels of the frame, scaled to w x h. `row` gets the BGRA lines from the top.
    fn read(&self, from: Rect, w: i32, h: i32, mut row: impl FnMut(usize, &[u8])) -> Result<()> {
        let ready = self.gpu.texture(w, h, true)?;
        let d = lock(&self.gpu.draw);
        unsafe {
            if (w, h) == (from.w, from.h) {
                let part = D3D11_BOX { left: from.x as u32, top: from.y as u32, front: 0, right: (from.x + w) as u32, bottom: (from.y + h) as u32, back: 1 };
                d.context.CopySubresourceRegion(&ready, 0, 0, 0, 0, &self.sheet.texture, 0, Some(&part));
            } else {
                let small = self.gpu.texture(w, h, false)?;
                let bitmap = |t: &ID3D11Texture2D| -> Result<_> { Ok(d.scale.CreateBitmapFromDxgiSurface(&t.cast::<IDXGISurface>()?, None)?) };
                let (to, picture) = (bitmap(&small)?, bitmap(&self.sheet.texture)?);
                let edges = |r: Rect| D2D_RECT_F { left: r.x as f32, top: r.y as f32, right: (r.x + r.w) as f32, bottom: (r.y + r.h) as f32 };
                d.scale.SetTarget(&to);
                d.scale.BeginDraw();
                d.scale.DrawBitmap(&picture, Some(&edges(Rect { x: 0, y: 0, w, h })), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(&edges(from)), None);
                let drawn = d.scale.EndDraw(None, None);
                d.scale.SetTarget(None);
                drawn?;
                d.context.CopyResource(&ready, &small);
            }
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            d.context.Map(&ready, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            for y in 0..h as usize { row(y, std::slice::from_raw_parts(m.pData.cast::<u8>().add(y * m.RowPitch as usize), w as usize * 4)); }
            d.context.Unmap(&ready, 0);
        }
        Ok(())
    }
    /// The size in its own pixels, which is that of `area` except for a window that Windows enlarges.
    pub fn size(&self) -> (i32, i32) { (self.sheet.w, self.sheet.h) }
    /// The whole frame as a picture whose longer edge is at most `max_edge`, like a screenshot.
    pub fn shot(&self, max_edge: u32) -> Result<Screenshot> {
        let (w, h) = shot::fit(self.sheet.w, self.sheet.h, max_edge);
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        self.read(Rect { x: 0, y: 0, w: self.sheet.w, h: self.sheet.h }, w, h, |_, line| pixels.extend_from_slice(line))?;
        shot::compress(&pixels, w, h, self.area, 0)?.1.context("no picture")
    }
    /// The same frame with these places on the desktop black as well.
    pub fn black_out(&self, places: &[Rect]) -> Result<Self> {
        let (a, sheet) = (self.area, self.gpu.sheet(self.sheet.w, self.sheet.h)?);
        ensure!(a.w > 0 && a.h > 0, "nothing to see");
        // Rounded outwards.
        let low = |v: i32, to: i32, of: i32| (i64::from(v) * i64::from(to)).div_euclid(i64::from(of)) as i32;
        let high = |v: i32, to: i32, of: i32| -low(-v, to, of);
        let black: Vec<Rect> = places.iter().filter_map(|r| overlap(*r, a)).map(|r| {
            let (x, y) = (low(r.x - a.x, sheet.w, a.w), low(r.y - a.y, sheet.h, a.h));
            Rect { x, y, w: high(r.x + r.w - a.x, sheet.w, a.w) - x, h: high(r.y + r.h - a.y, sheet.h, a.h) - y }
        }).collect();
        sheet.fill(&self.gpu, &self.sheet.texture, Some(&black));
        Ok(Self { sheet: Arc::new(sheet), ..self.clone() })
    }
    /// Puts the part that begins at (x, y) on `to`, black where the frame has nothing.
    pub(crate) fn copy(&self, x: i32, y: i32, to: &mut Canvas) -> Result<()> {
        let (width, w, h) = (to.w as usize * 4, to.w.min(self.sheet.w - x), to.h.min(self.sheet.h - y));
        if w < to.w || h < to.h { to.black(Rect { x: 0, y: 0, w: to.w, h: to.h }); }
        if w <= 0 || h <= 0 { return Ok(()); }
        let pixels = to.pixels_mut();
        self.read(Rect { x, y, w, h }, w, h, |n, line| pixels[n * width..][..line.len()].copy_from_slice(line))
    }
}

/// What the worker and the reader share. One frame at most, so a slow reader gets the newest one and never falls behind.
#[derive(Default)]
struct Slot { frame: Option<Frame>, paused: bool, pauses: u32, stopped: bool, ended: Option<String> }
type Shared = Arc<(Mutex<Slot>, Condvar)>;

/// Frames of a monitor or a window while it exists. Dropping it stops the capture.
pub struct Live { shared: Shared, wake: SyncSender<()> }

impl Live {
    /// Fails where Windows has no such capture, or only with a yellow border or the mouse pointer in it (before Windows 11).
    /// `check` runs on the capturing thread before every frame, so it must be quick.
    pub fn start(target: ShotTarget, check: impl FnMut() -> Option<Vec<String>> + Send + 'static) -> Result<Self> {
        let shared = Shared::default();
        let (wake, woken) = sync_channel(1);
        let (tx, ready) = std::sync::mpsc::channel();
        let (theirs, bell, check) = (shared.clone(), wake.clone(), Box::new(check) as Check);
        std::thread::Builder::new().name("skyfall-capture".into()).spawn(move || {
            let mut w = match Worker::new(target, check, theirs.clone(), bell) {
                Ok(w) => { let _ = tx.send(Ok(())); w }
                Err(e) => { let _ = tx.send(Err(e)); return }
            };
            let why = w.run(&woken).err().map(|e| format!("{e:#}"));
            let mut slot = lock(&theirs.0);
            (slot.frame, slot.ended) = (None, why);
            theirs.1.notify_all();
        })?;
        let live = Self { shared, wake };
        ready.recv_timeout(Duration::from_secs(4)).map_err(|_| anyhow!("Windows did not start the capture"))??;
        Ok(live)
    }
    /// The next frame on which something changed, or None if nothing did for `wait`. An error means there will be no more.
    pub fn next(&self, wait: Duration) -> Result<Option<Frame>> {
        let mut slot = self.shared.1.wait_timeout_while(lock(&self.shared.0), wait, |s| s.frame.is_none() && s.ended.is_none()).unwrap_or_else(PoisonError::into_inner).0;
        if let Some(why) = &slot.ended { bail!("{why}"); }
        Ok(slot.frame.take())
    }
    /// From when this returns there is no frame until `resume`, not even one from before. Nothing is captured meanwhile.
    pub fn pause(&self) { self.set(|s| { (s.paused, s.frame) = (true, None); s.pauses += 1; }); }
    /// Goes on with a new picture of everything. Also brings one without a pause, for a reader that could not use the last.
    pub fn resume(&self) { self.set(|s| { (s.paused, s.frame) = (false, None); s.pauses += 1; }); }
    fn set(&self, f: impl FnOnce(&mut Slot)) { f(&mut lock(&self.shared.0)); let _ = self.wake.try_send(()); }
}
impl Drop for Live { fn drop(&mut self) { self.set(|s| s.stopped = true); } }

/// One capture as Windows runs it.
struct Grab { pool: Direct3D11CaptureFramePool, session: GraphicsCaptureSession, size: SizeInt32, dirty: bool, opened: Instant, first: bool }
impl Drop for Grab { fn drop(&mut self) { let _ = self.session.Close(); let _ = self.pool.Close(); } }

enum Target { Monitor(HMONITOR), Window(i64) }

struct Worker {
    target: Target,
    check: Check,
    shared: Shared,
    wake: SyncSender<()>,
    gpu: Arc<Gpu>,
    grab: Option<Grab>,
    private: Private,
    /// What was black in the frame before, and what changed since then.
    black: Option<Vec<Rect>>,
    changed: Vec<Rect>,
    sheets: Vec<Arc<Sheet>>,
    last: Option<Frame>,
    /// Then a new capture is due, because this one has nothing more to say or may not be shown.
    again: Option<Instant>,
    failed: u32,
    /// How often there was a pause or a new start before this capture.
    pauses: u32,
}

impl Worker {
    fn new(target: ShotTarget, check: Check, shared: Shared, wake: SyncSender<()>) -> Result<Self> {
        ensure!(GraphicsCaptureSession::IsSupported()?, "Windows cannot capture the screen this way");
        let status = AppCapability::Create(windows::core::h!("graphicsCaptureWithoutBorder"))?.CheckAccess()?;
        ensure!(status == AppCapabilityAccessStatus::Allowed, "Windows does not let Skyfall capture without a border");
        let target = match target {
            ShotTarget::Monitor { index } => {
                let r = shot::monitor_rect(index)?;
                Target::Monitor(unsafe { MonitorFromRect(&RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }, MONITOR_DEFAULTTONULL) })
            }
            ShotTarget::Window { hwnd } => {
                ensure!(!win::minimized(win::hwnd(hwnd)), "that window is minimized");
                Target::Window(hwnd)
            }
        };
        let mut w = Self { target, check, shared, wake, gpu: Arc::new(Gpu::new()?), grab: None, private: Private::default(), black: None, changed: vec![], sheets: vec![], last: None, again: None, failed: 0, pauses: 0 };
        w.area()?;
        w.open()?;
        Ok(w)
    }

    /// Where the target is now; an error once it is gone.
    fn area(&self) -> Result<Rect> {
        match self.target {
            Target::Monitor(m) => {
                let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                ensure!(unsafe { GetMonitorInfoW(m, &mut mi) }.as_bool(), "that monitor is gone");
                Ok(win::rect(mi.rcMonitor))
            }
            Target::Window(h) => {
                ensure!(unsafe { IsWindow(Some(win::hwnd(h))) }.as_bool(), "that window no longer exists");
                Ok(win::frame(win::hwnd(h)))
            }
        }
    }

    /// Starts a capture if the check allows it. Its first frame shows everything as it is now.
    fn open(&mut self) -> Result<()> {
        (self.grab, self.again) = (None, Some(Instant::now() + RETRY));
        let Some(excluded) = (self.check)() else { lock(&self.shared.0).frame = None; return Ok(()) };
        if let Target::Window(h) = self.target && win::minimized(win::hwnd(h)) { return Ok(()); }
        // Looked up on both sides of the picture, in case a private window moves meanwhile.
        if let Target::Monitor(_) = self.target { self.private.look(Instant::now(), windows(&excluded)); }
        if self.gpu.lost() { (self.gpu, self.last, self.sheets) = (Arc::new(Gpu::new()?), None, vec![]); }
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe {
            match self.target { Target::Monitor(m) => interop.CreateForMonitor(m), Target::Window(h) => interop.CreateForWindow(win::hwnd(h)) }
        }?;
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&self.gpu.winrt, FORMAT, 2, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        let mut grab = Grab { pool, session, size, dirty: false, opened: Instant::now(), first: true };
        let s = &grab.session;
        s.SetIsBorderRequired(false)?;
        ensure!(!s.IsBorderRequired()?, "Windows would draw a border");
        s.SetIsCursorCaptureEnabled(false)?;
        grab.dirty = s.SetDirtyRegionMode(GraphicsCaptureDirtyRegionMode::ReportOnly).is_ok();
        let bell = |wake: SyncSender<()>| move || { let _ = wake.try_send(()); Ok(()) };
        let (frame, closed) = (bell(self.wake.clone()), bell(self.wake.clone()));
        grab.pool.FrameArrived(&TypedEventHandler::new(move |_, _| frame()))?;
        item.Closed(&TypedEventHandler::new(move |_, _| closed()))?;
        grab.session.StartCapture()?;
        (self.grab, self.again) = (Some(grab), None);
        Ok(())
    }

    fn run(&mut self, woken: &Receiver<()>) -> Result<()> {
        loop {
            // Nobody says so when a window moves or a monitor goes, so that is looked up now and then.
            let rest = self.again.map_or(Duration::from_millis(200), |t| t.saturating_duration_since(Instant::now()));
            let _ = woken.recv_timeout(rest.min(Duration::from_millis(200)));
            let (paused, stopped, pauses) = { let s = lock(&self.shared.0); (s.paused, s.stopped, s.pauses) };
            if stopped { return Ok(()); }
            if pauses != self.pauses { (self.grab, self.last, self.again, self.pauses) = (None, None, None, pauses); self.sheets.clear(); }
            if paused { continue; }
            let area = self.area()?;
            let due = self.again.is_some_and(|t| Instant::now() >= t) || if self.grab.is_some() { self.gpu.lost() } else { self.again.is_none() };
            let done = if due { self.open() } else { self.step(area) };
            match done {
                Ok(()) => self.failed = 0,
                Err(e) if self.failed < 40 => {
                    tracing::debug!("capture: {e:#}");
                    self.failed += 1;
                    (self.grab, self.again) = (None, Some(Instant::now() + RETRY));
                }
                Err(e) => return Err(e.context("the capture stopped")),
            }
        }
    }

    /// Hands out the newest frame, if there is one and it may be seen.
    fn step(&mut self, area: Rect) -> Result<()> {
        let Some(grab) = &mut self.grab else { return Ok(()) };
        let mut newest = None;
        while let Ok(f) = grab.pool.TryGetNextFrame() {
            // Regions of a frame that is left out count for the next one.
            if grab.dirty { self.changed.extend(f.DirtyRegions()?.into_iter().map(|r| Rect { x: r.X, y: r.Y, w: r.Width, h: r.Height })); }
            if let Some(old) = newest.replace(f) { old.Close()?; }
        }
        let Some(frame) = newest else { return self.moved(area) };
        let (size, at) = (frame.ContentSize()?, instant(frame.SystemRelativeTime()?.Duration)?);
        if at.max(grab.opened).elapsed() > STALE { self.again = Some(Instant::now()); return Ok(()); }
        if size != grab.size {
            // This one was cut off or has an empty edge. A new capture shows all of it, even if nothing changes any more.
            self.again = Some(Instant::now());
            return Ok(());
        }
        let first = std::mem::take(&mut grab.first) || !grab.dirty;
        let Some(excluded) = (self.check)() else {
            // Only a picture from after the next permission will do.
            lock(&self.shared.0).frame = None;
            (self.grab, self.again) = (None, Some(Instant::now() + RETRY));
            return Ok(());
        };
        let now = Instant::now();
        let black = match self.target {
            Target::Window(h) => (excluded.is_empty() || !shot::is_private(win::hwnd(h), &excluded)).then(Vec::new),
            Target::Monitor(_) => {
                let black = self.private.look(now, windows(&excluded));
                // Once it has faded out, somebody must see that the black place is free, even if nothing else happens.
                self.again = self.private.settled(now);
                if self.private.flying(now) { return Ok(()); }
                Some(black.into_iter().filter_map(|r| overlap(r, area)).map(|r| Rect { x: r.x - area.x, y: r.y - area.y, ..r }).collect())
            }
        };
        let whole = Rect { x: 0, y: 0, w: size.Width, h: size.Height };
        let mut changed = std::mem::take(&mut self.changed);
        // What goes on under a black place is nobody's business.
        changed.retain(|c| black.as_ref().is_some_and(|b| !b.iter().any(|b| overlap(*c, *b) == Some(*c))));
        match (&self.black, &black) {
            (Some(was), Some(is)) => changed.extend(was.iter().filter(|r| !is.contains(r)).chain(is.iter().filter(|r| !was.contains(r)))),
            (None, None) => {}
            _ => changed = vec![whole],
        }
        if first || self.last.as_ref().is_none_or(|l| l.size() != (whole.w, whole.h)) { changed = vec![whole]; }
        if changed.is_empty() { return self.moved(area); }
        self.black = black;
        // One nobody looks at any more, or a new one.
        self.sheets.retain(|s| (s.w, s.h) == (whole.w, whole.h));
        let at_hand = self.sheets.iter().position(|s| Arc::strong_count(s) == 1).map(|n| self.sheets.swap_remove(n));
        let sheet = match at_hand { Some(s) => s, None => Arc::new(self.gpu.sheet(whole.w, whole.h)?) };
        let surface: ID3D11Texture2D = unsafe { frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface() }?;
        sheet.fill(&self.gpu, &surface, self.black.as_deref());
        ensure!(!self.gpu.lost(), "the graphics device was lost");
        self.sheets.truncate(3);
        self.sheets.push(sheet.clone());
        let on_desktop = |r: Rect| {
            let s = |v: i32, to: i32, of: i32| (i64::from(v) * i64::from(to) / i64::from(of)) as i32;
            Rect { x: area.x + s(r.x, area.w, whole.w), y: area.y + s(r.y, area.h, whole.h), w: s(r.w, area.w, whole.w), h: s(r.h, area.h, whole.h) }
        };
        self.publish(Frame { gpu: self.gpu.clone(), sheet, at, area, changed: changed.into_iter().map(on_desktop).collect() });
        Ok(())
    }

    /// A window that only moved looks the same, but what is on it is somewhere else.
    fn moved(&mut self, area: Rect) -> Result<()> {
        if let Target::Window(h) = self.target && let Some(last) = &self.last && !win::minimized(win::hwnd(h))
            && (area.x, area.y) != (last.area.x, last.area.y) && (area.w, area.h) == (last.area.w, last.area.h) && (self.check)().is_some() {
            self.publish(Frame { area, at: Instant::now(), changed: vec![area], ..last.clone() });
        }
        Ok(())
    }

    fn publish(&mut self, mut f: Frame) {
        self.last = Some(f.clone());
        let mut slot = lock(&self.shared.0);
        if slot.paused || slot.pauses != self.pauses { return; }
        if let Some(unread) = slot.frame.take() { f.changed.extend(unread.changed); }
        // shortcut: more places than this count as everything; a finer union when a reader needs it.
        if f.changed.len() > 64 { f.changed = vec![f.area]; }
        slot.frame = Some(f);
        self.shared.1.notify_all();
    }
}

fn instant(hundred_ns: i64) -> Result<Instant> {
    let (mut now, mut second) = (0, 0);
    unsafe { QueryPerformanceCounter(&mut now)?; QueryPerformanceFrequency(&mut second)?; }
    let now = i128::from(now) * 10_000_000 / i128::from(second);
    Ok(Instant::now() - Duration::from_nanos((now - i128::from(hundred_ns)).clamp(0, i128::from(u32::MAX)) as u64 * 100))
}

fn hull(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
}

/// Private windows with their place, None while minimized or on another virtual desktop.
fn windows(excluded: &[String]) -> Vec<(i64, Option<Rect>)> {
    if excluded.is_empty() { return vec![]; }
    win::top_level().into_iter().filter(|h| unsafe { IsWindowVisible(*h) }.as_bool() && shot::is_private(*h, excluded))
        .map(|h| (win::id(h), (win::shown(h) && !win::minimized(h)).then(|| win::raw_rect(h)))).collect()
}

/// Where private windows are and may still be seen. A frame is a little older than the look at the windows, so every
/// place between two looks counts too.
#[derive(Default)]
struct Private { seen: Vec<(i64, Option<Rect>)>, trail: Vec<(Instant, Rect)>, fly: Option<Instant> }

impl Private {
    /// Everything to make black in a frame made between the last look and this one.
    fn look(&mut self, now: Instant, windows: Vec<(i64, Option<Rect>)>) -> Vec<Rect> {
        self.trail.retain(|(t, _)| now - *t < shot::FADE);
        for (h, was) in &self.seen {
            let is = windows.iter().find(|(o, _)| o == h).map(|(_, r)| *r);
            match (*was, is) {
                (Some(a), Some(Some(b))) if a != b => self.trail.push((now, hull(a, b))),
                (Some(a), None) => self.trail.push((now, a)),
                // Windows lets it fly to or from the taskbar or the side, across places nobody can name.
                (Some(r), Some(None)) | (None, Some(Some(r))) => { self.trail.push((now, r)); self.fly = Some(now); }
                _ => {}
            }
        }
        self.seen = windows;
        self.seen.iter().filter_map(|(_, r)| *r).chain(self.trail.iter().map(|(_, r)| *r)).collect()
    }
    fn flying(&self, now: Instant) -> bool { self.fly.is_some_and(|t| now - t < shot::FADE) }
    /// When nothing will be black any more only because something was there.
    fn settled(&self, now: Instant) -> Option<Instant> {
        self.trail.iter().map(|(t, _)| *t).chain(self.fly.filter(|_| self.flying(now))).max().map(|t| t + shot::FADE)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{atomic::Ordering::SeqCst, mpsc::channel};
    use windows::{
        Win32::{
            Foundation::{COLORREF, FILETIME, HWND, LPARAM, LRESULT, WPARAM},
            Graphics::Gdi::{BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, HALFTONE, InvalidateRect, PAINTSTRUCT, SRCCOPY, SetStretchBltMode, StretchBlt},
            System::{Com::CoIncrementMTAUsage, Threading::{GetCurrentProcess, GetProcessTimes}},
            UI::WindowsAndMessaging::*,
        },
        core::w,
    };

    /// WM_APP gives it another colour, WM_APP + 1 only to the 100 x 50 at (200, 100).
    unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            match m {
                WM_APP => { SetWindowLongPtrW(h, GWLP_USERDATA, wp.0 as isize); let _ = InvalidateRect(Some(h), None, false); LRESULT(0) }
                m if m == WM_APP + 1 => { SetWindowLongPtrW(h, GWLP_USERDATA, wp.0 as isize); let _ = InvalidateRect(Some(h), Some(&RECT { left: 200, top: 100, right: 300, bottom: 150 }), false); LRESULT(0) }
                WM_PAINT => {
                    let mut p = PAINTSTRUCT::default();
                    let dc = BeginPaint(h, &mut p);
                    let brush = CreateSolidBrush(COLORREF(GetWindowLongPtrW(h, GWLP_USERDATA) as u32));
                    FillRect(dc, &p.rcPaint, brush);
                    let _ = DeleteObject(brush.into());
                    let _ = EndPaint(h, &p);
                    LRESULT(0)
                }
                WM_CLOSE => { let _ = DestroyWindow(h); PostQuitMessage(0); LRESULT(0) }
                _ => DefWindowProcW(h, m, wp, l),
            }
        }
    }

    /// A window beside all monitors, where nobody sees it.
    pub(crate) struct Hidden(pub i64);
    impl Hidden {
        pub fn new(w: i32, h: i32) -> Self {
            crate::set_dpi_aware();
            let _ = unsafe { CoIncrementMTAUsage() }.unwrap();
            let (tx, rx) = channel();
            std::thread::spawn(move || unsafe {
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("SkyfallCapture"), ..Default::default() });
                let x = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 100;
                let hw = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT, w!("SkyfallCapture"), w!("skyfall-capture"), WS_POPUP, x, 40, w, h, None, None, None, None).unwrap();
                // Windows goes on drawing a layered window there.
                SetLayeredWindowAttributes(hw, COLORREF(0), 255, LWA_ALPHA).unwrap();
                let _ = ShowWindow(hw, SW_SHOWNOACTIVATE);
                tx.send(win::id(hw)).unwrap();
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).0 > 0 { DispatchMessageW(&m); }
            });
            Self(rx.recv().unwrap())
        }
        pub fn send(&self, m: u32, color: u32) { unsafe { PostMessageW(Some(win::hwnd(self.0)), m, WPARAM(color as usize), LPARAM(0)) }.unwrap(); }
        fn place(&self, dx: i32, w: i32, h: i32) {
            let r = win::raw_rect(win::hwnd(self.0));
            unsafe { SetWindowPos(win::hwnd(self.0), None, r.x + dx, r.y, w, h, SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS) }.unwrap();
        }
        /// From now on it is fully transparent and lets clicks through, wherever it goes.
        fn clear(&self) { unsafe { SetLayeredWindowAttributes(win::hwnd(self.0), COLORREF(0), 0, LWA_ALPHA) }.unwrap(); }
        pub fn target(&self) -> ShotTarget { ShotTarget::Window { hwnd: self.0 } }
    }
    impl Drop for Hidden { fn drop(&mut self) { let _ = unsafe { PostMessageW(Some(win::hwnd(self.0)), WM_CLOSE, WPARAM(0), LPARAM(0)) }; } }

    const S: Duration = Duration::from_secs(1);

    /// The colour at a place, as 0xBBGGRR.
    fn at(f: &Frame, x: i32, y: i32) -> u32 {
        let mut c = 0;
        f.read(Rect { x, y, w: 1, h: 1 }, 1, 1, |_, p| c = u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2])).unwrap();
        c
    }

    pub(crate) fn cpu() -> Duration {
        let mut t = [FILETIME::default(); 4];
        let [a, b, c, d] = &mut t;
        unsafe { GetProcessTimes(GetCurrentProcess(), a, b, c, d) }.unwrap();
        let n = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime)) * 100;
        Duration::from_nanos(n(t[2]) + n(t[3]))
    }
    fn show(what: &str, mut ms: Vec<f64>) {
        ms.sort_by(f64::total_cmp);
        if ms.is_empty() { return println!("{what:<44} nothing"); }
        println!("{what:<44} n={:<4} P50 {:>6.2}  P95 {:>6.2}  max {:>6.2} ms", ms.len(), ms[ms.len() / 2], ms[ms.len() * 95 / 100], ms[ms.len() - 1]);
    }
    fn phase(what: &str, f: &mut dyn FnMut()) {
        let (t, c) = (Instant::now(), cpu());
        f();
        println!("{what:<44} {:.1} % of one thread for {:.1} s", (cpu() - c).as_secs_f64() / t.elapsed().as_secs_f64() * 100.0, t.elapsed().as_secs_f64());
    }
    fn ms(t: Instant) -> f64 { t.elapsed().as_secs_f64() * 1000.0 }

    /// None on a PC without such captures, such as a build server.
    fn live(w: &Hidden, check: impl FnMut() -> Option<Vec<String>> + Send + 'static) -> Option<Live> {
        std::thread::sleep(S / 5);
        Live::start(w.target(), check).inspect_err(|e| eprintln!("not tested: {e:#}")).ok()
    }
    /// Frames until one fits.
    fn until(l: &Live, fits: impl Fn(&Frame) -> bool) -> Frame {
        let end = Instant::now() + 5 * S;
        while Instant::now() < end { if let Some(f) = l.next(S / 2).unwrap() && fits(&f) { return f; } }
        panic!("no such frame")
    }
    pub(crate) const RED: u32 = 0x0000FF;
    pub(crate) const GREEN: u32 = 0x00FF00;
    pub(crate) const BLUE: u32 = 0xFF0000;

    #[test]
    fn a_frame_comes_only_when_something_changed_and_says_where() {
        let w = Hidden::new(640, 400);
        w.send(WM_APP, RED);
        let Some(l) = live(&w, || Some(vec!["keepass".into()])) else { return };
        let f = until(&l, |f| at(f, 10, 10) == RED);
        assert_eq!((f.size(), f.area, &f.changed), ((640, 400), win::raw_rect(win::hwnd(w.0)), &vec![f.area]));
        let s = f.shot(320).unwrap();
        assert_eq!((s.width, s.height, s.scale, s.origin), (320, 200, 2.0, (f.area.x, f.area.y)));
        assert!(l.next(S / 2).unwrap().is_none(), "nothing changed");
        w.send(WM_APP + 1, BLUE);
        let g = until(&l, |f| at(f, 250, 120) == BLUE);
        assert!(at(&g, 10, 10) == RED && g.at > f.at);
        let place = Rect { x: g.area.x + 200, y: g.area.y + 100, w: 100, h: 50 };
        let near = |c: &Rect| overlap(*c, Rect { x: place.x - 2, y: place.y - 2, w: 104, h: 54 }) == Some(*c);
        assert!(g.changed == [g.area] || g.changed.iter().all(near), "{:?}", g.changed);
        // The frame from before is still what it was.
        assert_eq!(at(&f, 250, 120), RED);
        // Whoever comes late gets only the newest, with all places that changed.
        for c in [GREEN, BLUE, GREEN] { w.send(WM_APP, c); std::thread::sleep(S / 10); w.send(WM_APP + 1, RED); std::thread::sleep(S / 10); }
        let f = l.next(S).unwrap().unwrap();
        assert!(at(&f, 10, 10) == GREEN && at(&f, 250, 120) == RED && f.changed.iter().any(|c| c.w > 300), "{:?}", f.changed);
        assert!(l.next(S / 5).unwrap().is_none());
    }

    #[test]
    fn a_window_may_move_grow_and_close() {
        let w = Hidden::new(640, 400);
        w.send(WM_APP, RED);
        let Some(l) = live(&w, || Some(vec![])) else { return };
        let f = until(&l, |_| true);
        w.place(30, 640, 400);
        assert_eq!(until(&l, |g| g.area.x != f.area.x).area, Rect { x: f.area.x + 30, ..f.area });
        w.place(0, 900, 300);
        let f = until(&l, |f| f.size() == (900, 300));
        assert_eq!((f.area.w, f.area.h), (900, 300));
        w.send(WM_APP, BLUE);
        until(&l, |f| at(f, 890, 290) == BLUE);
        w.clear();
        let _ = unsafe { ShowWindowAsync(win::hwnd(w.0), SW_SHOWMINNOACTIVE) };
        std::thread::sleep(S / 2);
        while l.next(S / 5).expect("it may come back").is_some() {}
        w.send(WM_APP, GREEN);
        let _ = unsafe { ShowWindowAsync(win::hwnd(w.0), SW_SHOWNOACTIVATE) };
        let f = until(&l, |f| at(f, 890, 290) == GREEN);
        // As after a driver update.
        f.gpu.broken.store(true, SeqCst);
        w.send(WM_APP, RED);
        until(&l, |f| at(f, 890, 290) == RED && !f.gpu.broken.load(SeqCst));
        unsafe { PostMessageW(Some(win::hwnd(w.0)), WM_CLOSE, WPARAM(0), LPARAM(0)) }.unwrap();
        let end = Instant::now() + 2 * S;
        while l.next(S / 5).is_ok() { assert!(Instant::now() < end, "it ends with the window"); }
    }

    #[test]
    fn nothing_is_shown_while_paused_forbidden_or_private() {
        let w = Hidden::new(640, 400);
        w.send(WM_APP, RED);
        let state = Arc::new(Mutex::new(Some(vec![])));
        let s = state.clone();
        let Some(l) = live(&w, move || lock(&s).clone()) else { return };
        until(&l, |f| at(f, 10, 10) == RED);
        w.send(WM_APP, GREEN);
        std::thread::sleep(S / 10);
        l.pause();
        w.send(WM_APP, BLUE);
        assert!(l.next(S / 2).unwrap().is_none(), "paused");
        l.resume();
        assert_eq!(at(&l.next(S).unwrap().expect("a picture after the pause"), 10, 10), BLUE);
        *lock(&state) = None;
        w.send(WM_APP, RED);
        assert!(l.next(S / 2).unwrap().is_none(), "forbidden");
        w.send(WM_APP, GREEN);
        std::thread::sleep(S / 10);
        *lock(&state) = Some(vec![]);
        assert_eq!(at(&l.next(S).unwrap().expect("a picture after the permission"), 10, 10), GREEN);
        let me = std::env::current_exe().unwrap().file_stem().unwrap().to_string_lossy().to_lowercase();
        *lock(&state) = Some(vec![me]);
        w.send(WM_APP, RED);
        let f = l.next(S).unwrap().unwrap();
        assert_eq!((at(&f, 10, 10), at(&f, 639, 399)), (0, 0));
        w.send(WM_APP, BLUE);
        assert!(l.next(S / 2).unwrap().is_none(), "that something changes in it is private too");
    }

    #[test]
    fn the_guard_decides_about_live_frames() {
        use skyfall_core::guard::Sight;
        let w = Hidden::new(640, 400);
        w.send(WM_APP, RED);
        let Some(l) = live(&w, || Some(vec![])) else { return };
        let g = crate::guard::Guard::new(w.target(), vec![], None);
        let (f, sight) = g.frame(5 * S, || l.next(S).unwrap());
        assert_eq!((at(&f.unwrap(), 10, 10), sight), (RED, Sight::Show));
        // A reader that had to throw the frame away gets it again.
        assert!(l.next(S / 5).unwrap().is_none());
        l.resume();
        assert_eq!(at(&l.next(S).unwrap().unwrap(), 10, 10), RED);
    }

    #[test]
    fn a_live_picture_shows_the_window_but_never_a_private_app() {
        let w = Hidden::new(640, 400);
        w.send(WM_APP, RED);
        if live(&w, || Some(vec![])).is_none() { return; }
        let ShotTarget::Window { hwnd } = w.target() else { unreachable!() };
        let mut video = None;
        let start = Instant::now();
        let jpeg = loop {
            if let Some(j) = crate::Video::picture(&mut video, hwnd, &[]).unwrap() { break j; }
            assert!(start.elapsed() < 8 * S, "no picture");
        };
        let p = image::load_from_memory(&jpeg).unwrap().to_rgb8().get_pixel(320, 200).0;
        assert!(p[0] > 200 && p[1] < 60 && p[2] < 60, "{p:?}");
        // Asking again brings one although nothing changed.
        assert!(crate::Video::picture(&mut video, hwnd, &[]).unwrap().is_some());
        let me = win::owner(win::hwnd(hwnd)).1.unwrap();
        for _ in 0..3 { assert!(crate::Video::picture(&mut video, hwnd, std::slice::from_ref(&me)).unwrap().is_none()); }
        crate::Video::picture(&mut video, 0, &[]).unwrap();
        assert!(video.is_none());
    }

    #[test]
    fn black_places_are_cut_out_on_the_chip() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("not tested: no graphics chip") };
        let (from, to) = (gpu.sheet(64, 48).unwrap(), gpu.sheet(64, 48).unwrap());
        unsafe { lock(&gpu.draw).context.ClearRenderTargetView(&from.view, &[1.0; 4]) };
        // Partly outside, as a window half on another monitor is.
        to.fill(&gpu, &from.texture, Some(&[Rect { x: -5, y: 40, w: 10, h: 100 }, Rect { x: 20, y: 10, w: 4, h: 4 }]));
        let f = Frame { gpu: Arc::new(gpu), sheet: Arc::new(to), at: Instant::now(), area: Rect { x: -64, y: -48, w: 64, h: 48 }, changed: vec![] };
        let lit = |x, y| at(&f, x, y) == 0xFFFFFF;
        assert!(!lit(0, 40) && !lit(4, 47) && !lit(20, 10) && !lit(23, 13));
        assert!(lit(5, 40) && lit(0, 39) && lit(24, 13) && lit(23, 14) && lit(63, 47));
        assert_eq!(f.shot(32).unwrap().origin, (-64, -48));
        let g = f.black_out(&[Rect { x: -1, y: -100, w: 50, h: 200 }]).unwrap();
        assert!(at(&g, 63, 0) == 0 && at(&g, 62, 0) == 0xFFFFFF && at(&g, 20, 10) == 0 && lit(63, 0));
        let mut c = Canvas::new(10, 10).unwrap();
        c.pixels_mut().fill(7);
        f.copy(60, 40, &mut c).unwrap();
        assert!(c.pixels()[..16] == [255; 16] && c.pixels()[16..40] == [0; 24] && c.pixels()[8 * 40..] == [0; 80]);
    }

    #[test]
    fn a_private_window_stays_black_wherever_it_may_still_be_seen() {
        let r = |x, y| Rect { x, y, w: 10, h: 10 };
        let (t, ms) = (Instant::now(), Duration::from_millis);
        let mut p = Private::default();
        assert_eq!((p.look(t, vec![(1, Some(r(0, 0)))]), p.settled(t)), (vec![r(0, 0)], None));
        // It moved long after the last look, and the frame has it somewhere on the way.
        let t = t + ms(9000);
        assert!(p.look(t, vec![(1, Some(r(50, 20)))]).contains(&Rect { x: 0, y: 0, w: 60, h: 30 }));
        assert_eq!(p.settled(t), Some(t + shot::FADE));
        // It closed: Windows fades it out from now on, however long ago the last look was.
        let t = t + ms(9000);
        assert_eq!(p.look(t, vec![]), [r(50, 20)]);
        assert_eq!((p.look(t + ms(499), vec![]).len(), p.look(t + ms(501), vec![]).len(), p.settled(t + ms(501))), (1, 0, None));
        // On its way to and from the taskbar it can be anywhere.
        p.look(t, vec![(2, Some(r(0, 0)))]);
        assert!(!p.flying(t));
        p.look(t, vec![(2, None)]);
        assert!(p.flying(t) && p.flying(t + ms(499)) && !p.flying(t + ms(501)));
        let t = t + ms(9000);
        p.look(t, vec![(2, Some(r(0, 0)))]);
        assert!(p.flying(t) && p.settled(t) == Some(t + shot::FADE));
    }

    /// Prints how the old and the new way compare. Keeps nothing of what is on the screen.
    #[test]
    #[ignore = "looks at the screen, in memory only"]
    fn old_against_new() {
        let none = vec!["keepass".to_string()];
        let w = Hidden::new(1920, 1080);
        w.send(WM_APP, RED);
        std::thread::sleep(S / 2);
        let h = win::hwnd(w.0);
        let e = none.clone();
        show("window, start to first frame", (0..10).map(|_| { let e = e.clone(); let t = Instant::now(); let l = Live::start(w.target(), move || Some(e.clone())).unwrap(); l.next(S).unwrap().unwrap(); ms(t) }).collect());
        show("window, old, one picture", (0..40).map(|_| { let t = Instant::now(); shot::copy_window(h, &none).unwrap(); ms(t) }).collect());
        show("window, old, and as a jpeg of 1568", (0..9).map(|_| { let t = Instant::now(); shot::take(w.target(), 1568, &none, vec![], 0).unwrap(); ms(t) }).collect());
        let e = none.clone();
        let l = Live::start(w.target(), move || Some(e.clone())).unwrap();
        let f = l.next(S).unwrap().unwrap();
        let mut c = Canvas::new(1920, 1080).unwrap();
        show("window, new, read in full size", (0..40).map(|_| { let t = Instant::now(); f.copy(0, 0, &mut c).unwrap(); ms(t) }).collect());
        show("window, new, as a jpeg of 1568", (0..9).map(|_| { let t = Instant::now(); f.shot(1568).unwrap(); ms(t) }).collect());
        let (mut fast, mut age) = (vec![], vec![]);
        for i in 0..100u32 {
            std::thread::sleep(Duration::from_millis(40 + u64::from(i % 17)));
            let c = 0x010101 * (i % 50 + 1);
            let t = Instant::now();
            w.send(WM_APP, c);
            loop { let f = l.next(S).unwrap().unwrap(); if at(&f, 1900, 1070) == c { fast.push(ms(t)); age.push(f.at.elapsed().as_secs_f64() * 1000.0); break; } }
        }
        let slow = (0..40u32).map(|i| {
            std::thread::sleep(Duration::from_millis(40 + u64::from(i % 17)));
            let (c, t) = (0x010101 * (i % 50 + 60), Instant::now());
            w.send(WM_APP, c);
            loop { let p = shot::copy_window(h, &none).unwrap().0; if p.pixels()[0] == c as u8 { return ms(t); } }
        }).collect();
        show("window, old, change to picture", slow);
        show("window, new, change to frame", fast);
        show("window, new, made to frame", age);
        let mut n = 0;
        let mut colour = 0;
        phase("window, new, all frames", &mut || { let t = Instant::now(); n = 0; while t.elapsed() < 4 * S { colour = (colour + 1) % 200; w.send(WM_APP, colour); n += u32::from(l.next(Duration::from_millis(8)).unwrap().is_some()); } });
        println!("  {} frames a second", n / 4);
    }

    #[test]
    #[ignore = "looks at the screen, in memory only"]
    fn old_against_new_monitor() {
        crate::set_dpi_aware();
        let _ = unsafe { CoIncrementMTAUsage() }.unwrap();
        let none = vec!["keepass".to_string()];
        let m = shot::monitors().into_iter().find(|m| m.primary).unwrap();
        let target = ShotTarget::Monitor { index: m.index };
        let mut c = Canvas::new(m.rect.w, m.rect.h).unwrap();
        show("monitor, private windows looked up", (0..40).map(|_| { let t = Instant::now(); windows(&none); ms(t) }).collect());
        show("monitor, old, one picture", (0..40).map(|_| { let t = Instant::now(); shot::copy_screen(&c, m.rect, &none, &mut vec![]).unwrap(); ms(t) }).collect());
        show("monitor, old, and as a jpeg of 1568", (0..9).map(|_| { let t = Instant::now(); shot::take(target, 1568, &none, vec![], 0).unwrap(); ms(t) }).collect());
        let start = |e: Vec<String>| Live::start(target, move || Some(e.clone())).unwrap();
        show("monitor, start to first frame", (0..10).map(|_| { let t = Instant::now(); start(none.clone()).next(S).unwrap().unwrap(); ms(t) }).collect());
        let l = start(none.clone());
        let f = l.next(S).unwrap().unwrap();
        show("monitor, new, read in full size", (0..40).map(|_| { let t = Instant::now(); f.copy(0, 0, &mut c).unwrap(); ms(t) }).collect());
        show("monitor, new, as a jpeg of 1568", (0..9).map(|_| { let t = Instant::now(); f.shot(1568).unwrap(); ms(t) }).collect());
        show("monitor, new, read scaled to 1568", (0..40).map(|_| { let t = Instant::now(); f.read(Rect { x: 0, y: 0, ..m.rect }, 1568, 882, |_, _| {}).unwrap(); ms(t) }).collect());
        let small = Canvas::new(1568, 882).unwrap();
        show("old, only scaling to 1568", (0..40).map(|_| { let t = Instant::now(); unsafe { SetStretchBltMode(small.dc, HALFTONE); let _ = StretchBlt(small.dc, 0, 0, 1568, 882, Some(c.dc), 0, 0, c.w, c.h, SRCCOPY); } ms(t) }).collect());
        let paced = |each: &mut dyn FnMut()| { let t = Instant::now(); for i in 1..=150 { each(); std::thread::sleep((t + S * i / 30).saturating_duration_since(Instant::now())); } };
        phase("monitor, old, 30 pictures a second", &mut || paced(&mut || shot::copy_screen(&c, m.rect, &none, &mut vec![]).unwrap()));
        let (mut n, mut age, mut part) = (0, vec![], 0.0);
        phase("monitor, new, 30 looks a second, read", &mut || paced(&mut || if let Some(f) = l.next(Duration::ZERO).unwrap() { n += 1; f.copy(0, 0, &mut c).unwrap(); }));
        println!("  {n} of 150 had something new");
        phase("monitor, new, every frame, none read", &mut || { let t = Instant::now(); while t.elapsed() < 5 * S { if let Some(f) = l.next(S / 10).unwrap() { age.push(f.at.elapsed().as_secs_f64() * 1000.0); part += f.changed.iter().map(|r| f64::from(r.w) * f64::from(r.h)).sum::<f64>() / f64::from(f.area.w * f.area.h); } } });
        println!("  {} frames in 5 s, {:.0} % of the area changed on average", age.len(), part / age.len().max(1) as f64 * 100.0);
        show("monitor, new, made to frame", age);
        let w = Hidden::new(m.rect.w, m.rect.h);
        w.clear();
        unsafe { SetWindowPos(win::hwnd(w.0), Some(HWND_BOTTOM), m.rect.x, m.rect.y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE) }.unwrap();
        let (mut n, mut colour) = (0, 0);
        phase("monitor, new, unseen window changing", &mut || { let t = Instant::now(); while t.elapsed() < 3 * S { colour = (colour + 1) % 200; w.send(WM_APP, colour); n += u32::from(l.next(Duration::from_millis(8)).unwrap().is_some()); } });
        println!("  {} frames a second", n / 3);
        drop(w);
        phase("monitor, paused", &mut || { l.pause(); std::thread::sleep(3 * S); });
        drop(l);
        // An app that is open now, as if it were private.
        let Some(o) = win::list().into_iter().find(|w| !w.minimized && overlap(w.rect, m.rect).is_some()) else { return println!("no window to make black") };
        let was = f;
        let f = start(vec![o.app.to_lowercase()]).next(S).unwrap().unwrap();
        f.copy(0, 0, &mut c).unwrap();
        let r = overlap(o.rect, m.rect).unwrap();
        let lit = |c: &Canvas| (r.y - m.rect.y..r.y - m.rect.y + r.h).flat_map(|y| (r.x - m.rect.x..r.x - m.rect.x + r.w).map(move |x| ((y * m.rect.w + x) * 4) as usize)).filter(|i| c.pixels()[*i..i + 3] != [0; 3]).count();
        println!("a private window of {} pixels has {} that are not black", r.w * r.h, lit(&c));
        assert_eq!(lit(&c), 0);
        was.copy(0, 0, &mut c).unwrap();
        println!("  without being private: {}", lit(&c));
    }
}
