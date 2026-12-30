//! Brightness of the built-in screen, through the display driver.
use anyhow::{Context, Result, bail, ensure};
use skyfall_core::{Permit, VolumeOp};
use std::{fs::File, os::windows::io::AsRawHandle, time::Duration};
use windows::Win32::{Foundation::HANDLE, System::IO::DeviceIoControl};

const SUPPORTED: u32 = 0x23_0494;
const QUERY: u32 = 0x23_0498;
const SET: u32 = 0x23_049C;

fn io(lcd: &File, code: u32, input: &[u8], room: usize) -> Result<Vec<u8>> {
    let (mut out, mut n) = (vec![0u8; room], 0);
    let data = |b: &[u8]| (!b.is_empty()).then(|| b.as_ptr().cast());
    unsafe { DeviceIoControl(HANDLE(lcd.as_raw_handle()), code, data(input), input.len() as u32, (room > 0).then(|| out.as_mut_ptr().cast()), room as u32, Some(&mut n), None) }?;
    out.truncate(n as usize);
    Ok(out)
}

/// On mains or on battery, whichever counts now.
fn read(lcd: &File) -> Result<u8> {
    match io(lcd, QUERY, &[], 3)?[..] { [2, _, battery] => Ok(battery), [_, mains, _] => Ok(mains), _ => bail!("the screen did not tell its brightness") }
}

/// The level this screen knows that comes closest, and in the wanted direction when there is one.
fn target(op: VolumeOp, now: u8, known: &[u8]) -> Option<u8> {
    let (want, fits): (u8, Box<dyn Fn(u8) -> bool>) = match op {
        VolumeOp::Set(n) => (n.min(100), Box::new(|_| true)),
        VolumeOp::Up(n) => (now.saturating_add(n).min(100), Box::new(move |l| l > now)),
        VolumeOp::Down(n) => (now.saturating_sub(n), Box::new(move |l| l < now)),
        _ => return None,
    };
    Some(known.iter().copied().filter(|l| fits(*l)).min_by_key(|l| l.abs_diff(want)).unwrap_or(now))
}

pub fn brightness(op: VolumeOp, permit: &Permit) -> Result<(bool, String)> {
    let own_buttons = "Windows cannot change this screen's brightness; use the buttons on the screen";
    let lcd = File::options().read(true).write(true).open(r"\\.\LCD").context(own_buttons)?;
    let known = io(&lcd, SUPPORTED, &[], 256).context(own_buttons)?;
    ensure!(!known.is_empty(), own_buttons);
    let want = target(op, read(&lcd)?, &known).context("brightness can only be set, raised or lowered")?;
    permit.check()?;
    io(&lcd, SET, &[3, want, want], 0)?;
    // The screen fades there.
    Ok((crate::poll(Duration::from_millis(600), || read(&lcd).is_ok_and(|l| l == want)), format!("Brightness is {want}%")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picks_a_level_the_screen_has() {
        let (all, few): (Vec<u8>, _) = ((0..=100).collect(), [0, 25, 50, 75, 100]);
        assert_eq!(target(VolumeOp::Up(10), 95, &all), Some(100));
        assert_eq!(target(VolumeOp::Down(10), 5, &all), Some(0));
        assert_eq!(target(VolumeOp::Set(40), 100, &few), Some(50));
        assert_eq!(target(VolumeOp::Up(10), 50, &few), Some(75), "a small step still changes something");
        assert_eq!(target(VolumeOp::Up(10), 100, &few), Some(100));
        assert_eq!(target(VolumeOp::Mute, 50, &all), None);
    }
}
