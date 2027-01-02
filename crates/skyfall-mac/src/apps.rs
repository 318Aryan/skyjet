//! Installed apps, web addresses and the volume, through the tools that come with macOS.
use crate::{ax, poll, win};
use anyhow::{Context, Result, anyhow, bail, ensure};
use skyfall_core::{AppEntry, Permit, VolumeOp, address::{host, valid_url}, policy::is_browser};
use std::{path::{Path, PathBuf}, process::{Command, Stdio}, time::Duration};

pub fn installed() -> Vec<AppEntry> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut out: Vec<AppEntry> = ["/Applications", "/Applications/Utilities", "/System/Applications", "/System/Applications/Utilities", &format!("{home}/Applications")].iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path())).chain([PathBuf::from("/System/Library/CoreServices/Finder.app")])
        .filter(|p| p.extension().is_some_and(|e| e == "app")).filter_map(entry).collect();
    // Safari's folder is only linked there on some versions.
    let safari = Path::new("/System/Cryptexes/App/System/Applications/Safari.app");
    if safari.exists() && !out.iter().any(|a| a.name == "Safari") { out.extend(entry(safari.into())); }
    out.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    out
}
fn entry(p: PathBuf) -> Option<AppEntry> {
    let (name, id) = (p.file_stem()?.to_str()?.to_owned(), p.to_str()?.to_owned());
    Some(AppEntry { aliases: vec![win::app_name(&id)], id, name })
}

/// Runs one of Apple's own tools. What it prints comes back.
pub fn tool(path: &str, args: &[&str]) -> Result<String> {
    let o = Command::new(path).args(args).stdin(Stdio::null()).output().with_context(|| format!("{path} did not start"))?;
    ensure!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr).trim());
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_owned())
}

fn front() -> Option<skyfall_core::WindowInfo> { win::list().into_iter().find(|w| w.foreground) }

pub fn launch(app: &AppEntry, permit: &Permit) -> Result<(bool, String)> {
    permit.check()?;
    tool("/usr/bin/open", &[&app.id])?;
    let name = win::app_name(&app.id);
    let ok = poll(Duration::from_secs(8), || permit.cancelled() || front().is_some_and(|w| w.app == name));
    permit.check()?;
    Ok((ok, format!("Opened {}", app.name)))
}

pub fn open_path(path: &str, permit: &Permit) -> Result<(bool, String)> {
    let p = skyfall_core::clean_path(path)?;
    ensure!(p.exists(), "{} does not exist", p.display());
    let name = p.file_stem().unwrap_or(p.as_os_str()).to_string_lossy().to_lowercase();
    permit.check()?;
    tool("/usr/bin/open", &[p.to_str().context("this name cannot be used")?])?;
    let ok = poll(Duration::from_secs(4), || permit.cancelled() || front().is_some_and(|w| w.title.to_lowercase().contains(&name) || w.app == name));
    permit.check()?;
    Ok((ok, format!("Opened {}", p.display())))
}

/// The browser that links open in.
pub fn browser() -> Option<String> {
    crate::on_main(|_| {
        let any = objc2_foundation::NSURL::URLWithString(&objc2_foundation::NSString::from_str("https://example.com"))?;
        Some(win::app_name(&objc2_app_kit::NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&any)?.path()?.to_string()))
    }).ok().flatten()
}
/// In the browser with this process, or else in the one for links. Verified once a browser in front shows a page of that site.
pub fn open_url(url: &str, browser: Option<u32>, permit: &Permit) -> Result<(bool, String, serde_json::Value)> {
    let url = valid_url(url)?;
    permit.check()?;
    let app = browser.and_then(win::program).and_then(|p| Some(p[..p.find(".app/")? + 4].to_owned()));
    match &app { Some(app) => tool("/usr/bin/open", &["-a", app, url])?, None => tool("/usr/bin/open", &[url])? };
    let shown = || front().filter(|w| is_browser(&w.app)).filter(|w| win::open(w.hwnd).ok().and_then(|w| ax::page_address(&w)).is_some_and(|a| host(&a) == host(url)));
    let ok = poll(Duration::from_secs(8), || permit.cancelled() || shown().is_some());
    permit.check()?;
    Ok((ok, format!("Opened {url}"), front().filter(|w| ok && is_browser(&w.app)).map_or(serde_json::Value::Null, |w| serde_json::json!({"hwnd": w.hwnd}))))
}

fn sound() -> Result<(u8, bool)> {
    let t = tool("/usr/bin/osascript", &["-e", "set v to get volume settings", "-e", "(output volume of v as text) & \" \" & (output muted of v as text)"])?;
    let (level, muted) = t.split_once(' ').ok_or_else(|| anyhow!("macOS did not tell the volume"))?;
    // Some screens and mixers have no volume that a Mac can set.
    let Ok(level) = level.parse() else { bail!("the volume of this sound output cannot be changed from the Mac") };
    Ok((level, muted == "true"))
}
fn wanted(op: VolumeOp, (level, muted): (u8, bool)) -> (u8, bool) {
    match op {
        VolumeOp::Set(v) => (v.min(100), false), VolumeOp::Up(v) => (level.saturating_add(v).min(100), false), VolumeOp::Down(v) => (level.saturating_sub(v), muted),
        VolumeOp::Mute => (level, true), VolumeOp::Unmute => (level, false), VolumeOp::ToggleMute => (level, !muted),
    }
}
pub fn volume(op: VolumeOp, permit: &Permit) -> Result<(bool, String)> {
    let (level, muted) = wanted(op, sound()?);
    permit.check()?;
    tool("/usr/bin/osascript", &["-e", &format!("set volume output volume {level} output muted {muted}")])?;
    let (now, off) = sound()?;
    Ok((now.abs_diff(level) <= 1 && off == muted, if muted { "Sound is muted".into() } else { format!("Volume is {now}%") }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_usual_apps_are_found() {
        let a = installed();
        for n in ["Finder", "Safari", "TextEdit", "Calculator"] { assert_eq!(a.iter().filter(|e| e.name == n).count(), 1, "{n}"); }
    }
    #[test]
    fn volume_steps_stay_in_range_and_sound_unmutes() {
        assert_eq!(wanted(VolumeOp::Up(10), (95, true)), (100, false));
        assert_eq!((wanted(VolumeOp::Down(10), (5, true)), wanted(VolumeOp::ToggleMute, (40, false))), ((0, true), (40, true)));
    }
    #[test]
    fn only_web_links_are_opened() {
        let p = skyfall_core::Gate::new().permit();
        for u in ["file:///etc/passwd", "https://", "ssh://x", "https://a b", "/Applications"] { assert!(open_url(u, None, &p).is_err(), "{u}"); }
    }
}
