//! Receives the pictures of a running video, from the screen or from the camera, and keeps the newest.
use anyhow::{Result, ensure};
use objc2::{AnyThread, DefinedClass, define_class, msg_send, rc::Retained, runtime::NSObject};
use objc2_av_foundation::{AVCaptureConnection, AVCaptureOutput, AVCaptureVideoDataOutputSampleBufferDelegate};
use objc2_core_foundation::CFRetained;
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelFormatType_32BGRA};
use objc2_foundation::{NSError, NSObjectProtocol};
use objc2_screen_capture_kit::{SCStream, SCStreamDelegate, SCStreamOutput, SCStreamOutputType};
use skyfall_core::lock;
use std::{ptr::{NonNull, null_mut}, sync::Mutex};

/// A picture in memory, top-down BGRA.
pub struct Picture(pub CFRetained<CVPixelBuffer>);
// A pixel buffer may be used on any thread; `pixels` locks it.
unsafe impl Send for Picture {}
impl Picture {
    pub fn new(w: usize, h: usize) -> Result<Self> {
        let mut out = null_mut();
        let r = unsafe { CVPixelBufferCreate(None, w, h, kCVPixelFormatType_32BGRA, None, NonNull::from(&mut out)) };
        let Some(p) = NonNull::new(out).filter(|_| r == 0) else { anyhow::bail!("no memory for a picture ({r})") };
        Ok(Self(unsafe { CFRetained::from_raw(p) }))
    }
    pub fn size(&self) -> (usize, usize) { (CVPixelBufferGetWidth(&self.0), CVPixelBufferGetHeight(&self.0)) }
    /// Its bytes, and how many of them one row takes.
    pub fn pixels<T>(&self, f: impl FnOnce(&mut [u8], usize) -> T) -> Result<T> {
        let free = CVPixelBufferLockFlags(0);
        ensure!(unsafe { CVPixelBufferLockBaseAddress(&self.0, free) } == 0, "a picture could not be read");
        let (at, row, h) = (CVPixelBufferGetBaseAddress(&self.0).cast::<u8>(), CVPixelBufferGetBytesPerRow(&self.0), self.size().1);
        // Locked and of this size until it is unlocked below.
        let out = (!at.is_null()).then(|| f(unsafe { std::slice::from_raw_parts_mut(at, row * h) }, row));
        unsafe { CVPixelBufferUnlockBaseAddress(&self.0, free) };
        out.ok_or_else(|| anyhow::anyhow!("a picture could not be read"))
    }
}

#[derive(Default)]
pub struct Newest { picture: Option<Picture>, ended: bool }

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "SkyjetFrames"]
    #[ivars = Mutex<Newest>]
    pub struct Frames;

    unsafe impl NSObjectProtocol for Frames {}
    unsafe impl SCStreamOutput for Frames {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn screen(&self, _: &SCStream, buffer: &CMSampleBuffer, _: SCStreamOutputType) { self.keep(buffer); }
    }
    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Frames {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn camera(&self, _: &AVCaptureOutput, buffer: &CMSampleBuffer, _: &AVCaptureConnection) { self.keep(buffer); }
    }
    unsafe impl SCStreamDelegate for Frames {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _: &SCStream, _: &NSError) { lock(self.ivars()).ended = true; }
    }
);

impl Frames {
    pub fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(Mutex::default());
        unsafe { msg_send![super(this), init] }
    }
    fn keep(&self, buffer: &CMSampleBuffer) {
        // While nothing changes, macOS sends buffers without a picture.
        if let Some(p) = unsafe { buffer.image_buffer() } { lock(self.ivars()).picture = Some(Picture(p)); }
    }
    pub fn take(&self) -> Option<Picture> { lock(self.ivars()).picture.take() }
    /// macOS or the person ended it from outside.
    pub fn ended(&self) -> bool { lock(self.ivars()).ended }
}
