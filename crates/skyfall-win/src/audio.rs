//! Master volume and media transport.
use crate::{input, poll};
use anyhow::{Result, anyhow, bail};
use skyfall_core::{MediaOp, Permit, VolumeOp};
use std::time::Duration;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::{
    Media::Audio::{Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender},
    System::Com::{CLSCTX_ALL, CoCreateInstance},
    UI::Input::KeyboardAndMouse::*,
};

fn endpoint() -> Result<IAudioEndpointVolume> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia).map_err(|_| anyhow!("there is no sound output device"))?;
        Ok(device.Activate(CLSCTX_ALL, None)?)
    }
}

fn target(op: VolumeOp, now: u8) -> u8 {
    match op {
        VolumeOp::Set(n) => n.min(100),
        VolumeOp::Up(n) => now.saturating_add(n).min(100),
        VolumeOp::Down(n) => now.saturating_sub(n),
        _ => now,
    }
}

/// Current level in percent, and whether sound is muted.
pub fn read() -> Result<(u8, bool)> {
    let v = endpoint()?;
    unsafe { Ok(((v.GetMasterVolumeLevelScalar()? * 100.0).round() as u8, v.GetMute()?.as_bool())) }
}

pub fn volume(op: VolumeOp, permit: &Permit) -> Result<(bool, String)> {
    let v = endpoint()?;
    let (level, muted) = read()?;
    let want_level = target(op, level);
    let want_mute = match op {
        VolumeOp::Mute => true,
        VolumeOp::ToggleMute => !muted,
        VolumeOp::Down(_) => muted,
        // As with the volume keys, asking for sound also unmutes.
        _ => false,
    };
    permit.check()?;
    if want_level != level { unsafe { v.SetMasterVolumeLevelScalar(want_level as f32 / 100.0, std::ptr::null()) }?; }
    permit.check()?;
    if want_mute != muted { unsafe { v.SetMute(want_mute, std::ptr::null()) }?; }
    let ok = poll(Duration::from_millis(200), || read().is_ok_and(|(l, m)| l.abs_diff(want_level) <= 1 && m == want_mute));
    Ok((ok, if want_mute { "Sound is muted".into() } else { format!("Volume is {want_level}%") }))
}

fn title(s: &Session) -> Option<String> { Some(s.TryGetMediaPropertiesAsync().ok()?.join().ok()?.Title().ok()?.to_string()) }

pub fn media(op: MediaOp, permit: &Permit) -> Result<(bool, String)> {
    let session = Manager::RequestAsync().and_then(|m| m.join()).and_then(|m| m.GetCurrentSession()).ok();
    let status = |s: &Session| s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).ok();
    let was = session.as_ref().and_then(status);
    let playing = was == Some(Status::Playing);
    let before = session.as_ref().and_then(title);
    let done = |now: Option<Status>| match op {
        MediaOp::Play => now == Some(Status::Playing),
        MediaOp::Pause => matches!(now, Some(Status::Paused | Status::Stopped)),
        MediaOp::Stop => matches!(now, Some(Status::Stopped | Status::Closed | Status::Paused)),
        MediaOp::PlayPause => now.is_some() && (now == Some(Status::Playing)) != playing,
        MediaOp::Next | MediaOp::Previous => false,
    };
    let what = before.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| "media".into());
    if !matches!(op, MediaOp::PlayPause) && done(was) { return Ok((true, format!("{what} is already {}", if playing { "playing" } else { "not playing" }))); }

    permit.check()?;
    let accepted = session.as_ref().is_some_and(|s| {
        match op {
            MediaOp::Play => s.TryPlayAsync(),
            MediaOp::Pause => s.TryPauseAsync(),
            MediaOp::PlayPause => s.TryTogglePlayPauseAsync(),
            MediaOp::Next => s.TrySkipNextAsync(),
            MediaOp::Previous => s.TrySkipPreviousAsync(),
            MediaOp::Stop => s.TryStopAsync(),
        }.and_then(|a| a.join()).unwrap_or(false)
    });
    if !accepted {
        // The play key toggles, so pressing it to pause something unknown could start it instead.
        if matches!(op, MediaOp::Pause | MediaOp::Stop) && !playing { bail!("nothing is playing"); }
        input::press(match op {
            MediaOp::Next => VK_MEDIA_NEXT_TRACK,
            MediaOp::Previous => VK_MEDIA_PREV_TRACK,
            MediaOp::Stop => VK_MEDIA_STOP,
            _ => VK_MEDIA_PLAY_PAUSE,
        }, permit)?;
    }
    let Some(s) = session else { return Ok((false, "Pressed the media key; no player reported back".into())) };
    let ok = match op {
        MediaOp::Next | MediaOp::Previous => poll(Duration::from_millis(1500), || title(&s).is_some_and(|t| !t.is_empty() && Some(&t) != before.as_ref())),
        _ => poll(Duration::from_millis(1000), || done(status(&s))),
    };
    Ok((ok, format!("{op:?}: {}", title(&s).filter(|t| !t.is_empty()).unwrap_or(what))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_targets_stay_in_range() {
        assert_eq!(target(VolumeOp::Set(250), 10), 100);
        assert_eq!(target(VolumeOp::Up(20), 90), 100);
        assert_eq!(target(VolumeOp::Down(20), 10), 0);
        assert_eq!(target(VolumeOp::Mute, 42), 42);
    }
}
