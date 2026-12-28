//! WASAPI in shared, event-driven mode. Windows converts to and from the device format, so everything here is mono.
use anyhow::{Context, Result, bail};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::{collections::VecDeque, time::{Duration, Instant}};
use wasapi::*;

/// 100 ns units. Room for scheduling hiccups; it does not delay anything, because each event is read at once.
const BUFFER: i64 = 1_000_000;

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct InputDevice { pub id: String, pub name: String }

fn com() -> Result<DeviceEnumerator> {
    initialize_mta().ok()?;
    Ok(DeviceEnumerator::new()?)
}

pub fn input_devices() -> Result<Vec<InputDevice>> {
    // A thread of its own, because the caller's thread may already use the other COM threading model.
    std::thread::spawn(|| {
        com()?.get_device_collection(&Direction::Capture)?.into_iter()
            .map(|d| { let d = d?; Ok(InputDevice { id: d.get_id()?, name: d.get_friendlyname()? }) }).collect()
    }).join().map_err(|_| anyhow::anyhow!("listing microphones failed"))?
}

/// Records until `keep` turns false. The device is released on return, which clears the Windows microphone indicator.
/// With `loopback` it records what the default speakers play. An error means the device is gone: call again to recover.
pub fn capture(device: Option<&str>, loopback: bool, keep: impl Fn() -> bool, mut out: impl FnMut(Vec<f32>)) -> Result<()> {
    let devices = com()?;
    let (direction, role) = if loopback { (Direction::Render, Role::Console) } else { (Direction::Capture, Role::Communications) };
    let endpoint = match device {
        Some(id) => devices.get_device(id).context("the chosen microphone is not connected")?,
        None => devices.get_default_device_for_role(&direction, &role).context(if loopback { "no speakers" } else { "no microphone" })?,
    };
    let id = endpoint.get_id()?;
    let mut client = endpoint.get_iaudioclient()?;
    if !loopback { client.set_properties(AudioClientProperties::new().set_category(StreamCategory::Communications))? }
    client.initialize_client(&WaveFormat::new(32, 32, &SampleType::Float, 16_000, 1, None), &Direction::Capture,
        &StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: BUFFER })?;
    if !loopback {
        let aec = client.is_aec_supported().unwrap_or(false);
        tracing::info!(aec, "microphone opened");
    }
    let (ready, reader) = (client.set_get_eventhandle()?, client.get_audiocaptureclient()?);
    client.start_stream()?;
    let (mut bytes, mut heard, mut checked) = (VecDeque::new(), Instant::now(), Instant::now());
    while keep() {
        let signalled = ready.wait_for_event(100).is_ok();
        while reader.get_next_packet_size()?.unwrap_or(0) > 0 { reader.read_from_device_to_deque(&mut bytes)?; }
        if !bytes.is_empty() {
            heard = Instant::now();
            out(bytes.make_contiguous().as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect());
            bytes.clear();
        }
        if !loopback && !signalled && heard.elapsed() > Duration::from_secs(3) { bail!("the microphone stopped sending audio") }
        if device.is_none() && checked.elapsed() > Duration::from_secs(1) {
            checked = Instant::now();
            // Someone plugged in a headset: follow the new default.
            if devices.get_default_device_for_role(&direction, &role)?.get_id()? != id { break }
        }
    }
    client.stop_stream()?;
    Ok(())
}

/// Plays 16-bit mono PCM on the default speakers.
pub struct Player { client: AudioClient, out: AudioRenderClient, ready: Handle }

impl Player {
    pub fn new(rate: usize) -> Result<Self> {
        let mut client = com()?.get_default_device(&Direction::Render).context("no speakers")?.get_iaudioclient()?;
        client.initialize_client(&WaveFormat::new(16, 16, &SampleType::Int, rate, 1, None), &Direction::Render,
            &StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: BUFFER / 2 })?;
        let (ready, out) = (client.set_get_eventhandle()?, client.get_audiorenderclient()?);
        client.start_stream()?;
        Ok(Self { client, out, ready })
    }
    /// Returns early, with the sound already cut, once `keep` is false.
    pub fn play(&self, mut pcm: &[u8], keep: impl Fn() -> bool, quiet: &AtomicBool) -> Result<()> {
        while keep() && !pcm.is_empty() {
            let n = (self.client.get_available_space_in_frames()? as usize).min(pcm.len() / 2);
            if n == 0 {
                if pcm.len() < 2 { break }
                self.ready.wait_for_event(1000).context("the speakers stopped")?;
                continue;
            }
            let (now, later) = pcm.split_at(n * 2);
            if quiet.load(Relaxed) { self.out.write_to_device(n, &now.as_chunks().0.iter().flat_map(|s| (i16::from_le_bytes(*s) / 4).to_le_bytes()).collect::<Vec<_>>(), None)? }
            else { self.out.write_to_device(n, now, None)? }
            pcm = later;
        }
        if !keep() { self.client.stop_stream()? }
        Ok(())
    }
    pub fn drain(&self, keep: impl Fn() -> bool) -> Result<()> {
        while keep() && self.client.get_current_padding()? > 0 { self.ready.wait_for_event(1000).context("the speakers stopped")?; }
        Ok(self.client.stop_stream()?)
    }
}
