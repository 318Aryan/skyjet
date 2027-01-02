//! Core Audio through cpal: the device's own format is brought to 16 kHz mono here.
use anyhow::{Context, Result, bail, ensure};
use cpal::{FromSample, SampleFormat, SizedSample, traits::{DeviceTrait, HostTrait, StreamTrait}};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use std::{sync::mpsc::{self, RecvTimeoutError, Sender}, time::{Duration, Instant}};

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct InputDevice { pub id: String, pub name: String }

pub fn input_devices() -> Result<Vec<InputDevice>> {
    cpal::default_host().input_devices()?.map(|d| Ok(InputDevice { id: d.id()?.to_string(), name: d.description()?.name().into() })).collect()
}

/// Asks the person the first time, and waits for the answer. Without this a forbidden microphone would only deliver silence.
fn allowed(keep: &impl Fn() -> bool) -> Result<()> {
    let audio = unsafe { AVMediaTypeAudio }.context("macOS has no microphone access")?;
    let status = || unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) };
    if status() == AVAuthorizationStatus::NotDetermined {
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &block2::RcBlock::new(|_| {})) };
        while status() == AVAuthorizationStatus::NotDetermined && keep() { std::thread::sleep(Duration::from_millis(100)); }
    }
    ensure!(!keep() || status() == AVAuthorizationStatus::Authorized, "macOS does not let Skyjet use the microphone. Allow it in System Settings, Privacy & Security, Microphone");
    Ok(())
}

/// Sends the mean of all channels.
fn open<T: SizedSample>(device: &cpal::Device, config: cpal::StreamConfig, tx: Sender<Result<Vec<f32>, cpal::Error>>) -> Result<cpal::Stream, cpal::Error> where f32: FromSample<T> {
    let (n, failed) = (usize::from(config.channels).max(1), tx.clone());
    device.build_input_stream(config, move |data: &[T], _| {
        let _ = tx.send(Ok(data.chunks_exact(n).map(|f| f.iter().map(|s| f32::from_sample_(*s)).sum::<f32>() / n as f32).collect()));
    }, move |e| { let _ = failed.send(Err(e)); }, None)
}

/// Records until `keep` turns false. The device is released on return, which clears the macOS microphone indicator.
/// With `loopback` it records what the default speakers play. An error means the device is gone: call again to recover.
pub fn capture(device: Option<&str>, loopback: bool, keep: impl Fn() -> bool, mut out: impl FnMut(Vec<f32>)) -> Result<()> {
    if !loopback { allowed(&keep)?; }
    let host = cpal::default_host();
    let default = || if loopback { host.default_output_device() } else { host.default_input_device() };
    let endpoint = match device {
        Some(id) => id.parse().ok().and_then(|id| host.device_by_id(&id)).context("the chosen microphone is not connected")?,
        None => default().context(if loopback { "no speakers" } else { "no microphone" })?,
    };
    let id = endpoint.id()?;
    let format = if loopback { endpoint.default_output_config() } else { endpoint.default_input_config() }?;
    let (config, (tx, rx)) = (format.config(), mpsc::channel());
    let rate = config.sample_rate as i32;
    let stream = match format.sample_format() {
        SampleFormat::F32 => open::<f32>(&endpoint, config, tx),
        SampleFormat::I16 => open::<i16>(&endpoint, config, tx),
        SampleFormat::I32 => open::<i32>(&endpoint, config, tx),
        other => bail!("the sound device uses an unknown format ({other})"),
    }?;
    stream.play()?;
    if !loopback { tracing::info!(rate, "microphone opened"); }
    let to_16k = (rate != crate::asr::RATE).then(|| sherpa_onnx::LinearResampler::create(rate, crate::asr::RATE).context("the sample rate cannot be changed")).transpose()?;
    let (mut heard, mut checked) = (Instant::now(), Instant::now());
    while keep() {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(pcm)) => { heard = Instant::now(); out(match &to_16k { Some(r) => r.resample(&pcm, false), None => pcm }); }
            Ok(Err(e)) if matches!(e.kind(), cpal::ErrorKind::DeviceChanged | cpal::ErrorKind::Xrun) => {}
            Ok(Err(e)) => return Err(e.into()),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => bail!("the microphone is gone"),
        }
        if !loopback && heard.elapsed() > Duration::from_secs(3) { bail!("the microphone stopped sending audio") }
        if device.is_none() && checked.elapsed() > Duration::from_secs(1) {
            checked = Instant::now();
            // Someone plugged in a headset: follow the new default.
            if default().and_then(|d| d.id().ok()) != Some(id.clone()) { break }
        }
    }
    Ok(())
}
