//! What macOS lets Skyjet do. Input Monitoring is not needed: Accessibility includes it.
use anyhow::{Context, Result, bail};
use block2::RcBlock;
use objc2_application_services::{AXIsProcessTrusted, AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString, CFType};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};

/// `screen` turns true only after Skyjet has been started again.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Permissions { pub microphone: bool, pub accessibility: bool, pub screen: bool }

fn microphone() -> Result<AVAuthorizationStatus> {
    Ok(unsafe { AVCaptureDevice::authorizationStatusForMediaType(AVMediaTypeAudio.context("macOS has no microphone access")?) })
}

pub fn permissions() -> Permissions {
    Permissions { microphone: microphone().is_ok_and(|s| s == AVAuthorizationStatus::Authorized), accessibility: unsafe { AXIsProcessTrusted() }, screen: CGPreflightScreenCaptureAccess() }
}

/// macOS shows its own question the first time. It also puts Skyjet into the list in System Settings.
fn ask_accessibility() -> bool {
    let ask = CFDictionary::<CFString, CFType>::from_slices(&[unsafe { kAXTrustedCheckOptionPrompt }], &[CFBoolean::new(true).as_ref()]);
    unsafe { AXIsProcessTrustedWithOptions(Some(ask.as_ref())) }
}

/// Asks for one of them, and opens its place in System Settings where a question alone is not enough.
pub fn ask_permission(which: &str) -> Result<()> {
    let pane = match which {
        "microphone" if microphone()? == AVAuthorizationStatus::NotDetermined => {
            unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(AVMediaTypeAudio.context("macOS has no microphone access")?, &RcBlock::new(|_| {})) };
            return Ok(());
        }
        "microphone" => "Privacy_Microphone",
        "accessibility" => { ask_accessibility(); "Privacy_Accessibility" }
        "screen" => { CGRequestScreenCaptureAccess(); "Privacy_ScreenCapture" }
        _ => bail!("unknown permission"),
    };
    std::process::Command::new("/usr/bin/open").arg(format!("x-apple.systempreferences:com.apple.preference.security?{pane}")).spawn().context("System Settings could not be opened")?;
    Ok(())
}

/// What macOS does not let Skyjet do yet, in words for the user.
pub fn missing_permissions() -> Vec<String> {
    let (hands, eyes) = (ask_accessibility(), CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess());
    let mut out = vec![];
    if !hands { out.push("Skyjet cannot use other apps yet. Open System Settings, Privacy & Security, Accessibility and switch on Skyjet. Until then it only talks.".into()); }
    if !eyes { out.push("Skyjet cannot see the screen yet. Open System Settings, Privacy & Security, Screen & System Audio Recording, switch on Skyjet, and start it again.".into()); }
    out
}
