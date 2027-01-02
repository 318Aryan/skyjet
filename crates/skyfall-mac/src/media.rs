//! The media keys, and whether any app makes sound. macOS tells no app what is playing, only who uses the speakers.
use crate::{input, poll};
use anyhow::{Result, bail};
use skyfall_core::{MediaOp, Permit, lock};
use std::{ffi::c_void, sync::Mutex, time::{Duration, Instant}};

#[repr(C)]
struct Address { what: u32, scope: u32, element: u32 }
#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyDataSize(object: u32, address: &Address, n: u32, qualifier: *const c_void, size: &mut u32) -> i32;
    fn AudioObjectGetPropertyData(object: u32, address: &Address, n: u32, qualifier: *const c_void, size: &mut u32, data: *mut c_void) -> i32;
}
fn ask(object: u32, what: &[u8; 4]) -> Option<Vec<u32>> {
    let (a, mut size) = (Address { what: u32::from_be_bytes(*what), scope: u32::from_be_bytes(*b"glob"), element: 0 }, 0);
    unsafe {
        if AudioObjectGetPropertyDataSize(object, &a, 0, std::ptr::null(), &mut size) != 0 { return None; }
        let mut out = vec![0u32; size as usize / 4];
        size = out.len() as u32 * 4;
        if AudioObjectGetPropertyData(object, &a, 0, std::ptr::null(), &mut size, out.as_mut_ptr().cast()) != 0 { return None; }
        out.truncate(size as usize / 4);
        Some(out)
    }
}
/// None before macOS 14.2, which does not say.
pub fn playing() -> Option<bool> {
    let one = |p, what| ask(p, what).and_then(|v| v.first().copied());
    Some(ask(1, b"prs#")?.into_iter().any(|p| one(p, b"ppid") != Some(std::process::id()) && one(p, b"piro") == Some(1)))
}

/// What the last key should have led to. Browsers hold on to the speakers for some seconds after a pause, so until then this is known better.
static LED_TO: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
const HOLD_ON: Duration = Duration::from_secs(10);

pub fn media(op: MediaOp, permit: &Permit) -> Result<(bool, String)> {
    let heard = playing();
    let was = lock(&LED_TO).filter(|l| l.0.elapsed() < HOLD_ON).map(|l| l.1).or(heard);
    let (key, what) = match op {
        MediaOp::Next => (17, "Pressed the key for the next one"),
        MediaOp::Previous => (18, "Pressed the key for the one before"),
        MediaOp::Play if was == Some(true) => return Ok((true, "Something is playing already".into())),
        // The key toggles, so pressing it to pause could start something instead.
        MediaOp::Pause | MediaOp::Stop if was == Some(false) => bail!("nothing is playing"),
        MediaOp::Pause | MediaOp::Stop if was.is_none() => bail!("this version of macOS does not say whether something is playing, and the key could start it instead"),
        _ => (16, "Pressed the play and pause key"),
    };
    input::media_key(key, permit)?;
    if key == 16 { *lock(&LED_TO) = was.map(|w| (Instant::now(), !w)); }
    let toggled = key == 16 && was.is_some() && heard == was && poll(Duration::from_millis(1500), || permit.cancelled() || playing() != was);
    permit.check()?;
    Ok((toggled, what.into()))
}
