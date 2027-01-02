//! Fetches the speech models with the curl and tar that ship with Windows, and checks each file before using it.
use skyfall_core::lock;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Mutex, atomic::{AtomicBool, Ordering::Relaxed}};
use std::time::Duration;

#[derive(Deserialize)]
pub struct Part { pub to: String, pub url: String, pub sha256: String, pub bytes: u64, pub optional: bool }

#[derive(Clone, Default, Serialize)]
pub struct Progress { pub active: bool, pub done: u64, pub total: u64, pub doing: String, pub error: Option<String> }

static PROGRESS: Mutex<Progress> = Mutex::new(Progress { active: false, done: 0, total: 0, doing: String::new(), error: None });
static CANCEL: AtomicBool = AtomicBool::new(false);
static CURL: Mutex<Option<Child>> = Mutex::new(None);

pub fn progress() -> Progress { lock(&PROGRESS).clone() }
pub fn parts() -> Vec<Part> { serde_json::from_str(include_str!("../../scripts/models.json")).expect("models.json is checked by a test") }
/// Everything voice needs is in `dir`.
pub fn complete(dir: &Path) -> bool { parts().iter().all(|p| p.optional || dir.join(&p.to).exists()) }

/// What is not there yet, with the files of the second model if they are named.
pub fn missing(dir: &Path, second: Option<[&str; 2]>) -> Vec<Part> {
    parts().into_iter().filter(|p| (!p.optional || second.is_some_and(|s| s.contains(&p.to.as_str()))) && !dir.join(&p.to).exists()).collect()
}

/// Stops a download. What has arrived is kept, so the next one continues from there.
pub fn cancel() {
    CANCEL.store(true, Relaxed);
    if let Some(c) = &mut *lock(&CURL) { let _ = c.kill(); }
}

/// Blocks until the models are in place. Progress and errors are read through `progress`.
pub fn download(dir: &Path, second: Option<[&str; 2]>) -> Result<()> {
    let wanted = missing(dir, second);
    {
        let mut p = lock(&PROGRESS);
        ensure!(!p.active, "a download is already running");
        *p = Progress { active: true, total: wanted.iter().map(|w| w.bytes).sum(), ..Default::default() };
    }
    CANCEL.store(false, Relaxed);
    let r = fetch_all(dir, &wanted);
    let mut p = lock(&PROGRESS);
    p.active = false;
    p.error = r.as_ref().err().map(|e| if CANCEL.load(Relaxed) { "Stopped. It continues from here next time.".into() } else { format!("{e:#}") });
    r
}

fn fetch_all(dir: &Path, wanted: &[Part]) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    // Archive and unpacked model are on the disk together for a moment.
    let need = wanted.iter().map(|p| p.bytes * 5 / 2).sum::<u64>();
    let free = free_space(dir)?;
    ensure!(free > need, "not enough disk space: {:.1} GB needed, {:.1} GB free", need as f64 / 1e9, free as f64 / 1e9);
    let mut before = 0;
    for p in wanted { fetch(dir, p, before)?; before += p.bytes; }
    Ok(())
}

fn fetch(dir: &Path, p: &Part, before: u64) -> Result<()> {
    let (to, part) = (dir.join(&p.to), dir.join(format!("{}.download", p.to)));
    let size = || std::fs::metadata(&part).map_or(0, |m| m.len());
    let say = |doing: &str, done: u64| { let mut s = lock(&PROGRESS); s.doing = doing.into(); s.done = before + done.min(p.bytes); };
    say("Downloading", size());
    if size() != p.bytes {
        let child = crate::agent::quiet(&system("curl.exe"))
            .args(["-fsSL", "--retry", "5", "--connect-timeout", "20", "--speed-limit", "1000", "--speed-time", "60", "-C", "-", "-o"]).arg(&part).arg(&p.url)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().context("could not start curl")?;
        *lock(&CURL) = Some(child);
        let status = loop {
            if CANCEL.load(Relaxed) && let Some(c) = &mut *lock(&CURL) { let _ = c.kill(); }
            if let Some(s) = lock(&CURL).as_mut().context("the download was lost")?.try_wait()? { break s; }
            say("Downloading", size());
            std::thread::sleep(Duration::from_millis(200));
        };
        let mut why = String::new();
        if let Some(mut c) = lock(&CURL).take() && let Some(e) = &mut c.stderr { let _ = e.read_to_string(&mut why); }
        if CANCEL.load(Relaxed) { bail!("stopped"); }
        ensure!(status.success(), "the download did not finish. Check the internet connection and try again. {}", why.trim());
    }
    say("Checking", p.bytes);
    if hash(&part)? != p.sha256 {
        std::fs::remove_file(&part)?;
        bail!("a downloaded file was damaged, so it was deleted. Try again");
    }
    if p.url.ends_with(".tar.bz2") {
        say("Unpacking", p.bytes);
        // Unpacked beside the target and renamed, so an interrupted run never leaves half a model.
        let tmp = dir.join(format!("{}.unpack", p.to));
        if tmp.exists() { std::fs::remove_dir_all(&tmp)?; }
        std::fs::create_dir(&tmp)?;
        let s = crate::agent::quiet(&system("tar.exe")).arg("-xf").arg(&part).arg("-C").arg(&tmp).args(["--strip-components", "1", "--exclude", "*/test_wavs*"]).status()?;
        ensure!(s.success(), "could not unpack {}", part.display());
        std::fs::rename(&tmp, &to)?;
        std::fs::remove_file(&part)?;
    } else if p.url.ends_with(".gz") {
        say("Unpacking", p.bytes);
        let tmp = dir.join(format!("{}.unpack", p.to));
        std::io::copy(&mut flate2::read::GzDecoder::new(std::fs::File::open(&part)?), &mut std::fs::File::create(&tmp)?)?;
        std::fs::rename(&tmp, &to)?;
        std::fs::remove_file(&part)?;
    } else {
        std::fs::rename(&part, &to)?;
    }
    Ok(())
}

/// By full path, so a program of the same name elsewhere cannot run instead.
#[cfg(windows)]
pub fn system(exe: &str) -> PathBuf { PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32").join(exe) }

fn hash(f: &Path) -> Result<String> {
    let (mut f, mut h, mut b) = (std::fs::File::open(f)?, Sha256::new(), vec![0; 1 << 20]);
    loop { match f.read(&mut b)? { 0 => break, n => h.update(&b[..n]) } }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(target_os = "macos")]
pub fn system(exe: &str) -> PathBuf { std::path::Path::new("/usr/bin").join(exe.trim_end_matches(".exe")) }

#[cfg(target_os = "macos")]
use crate::mac::free_space;
#[cfg(windows)]
fn free_space(dir: &Path) -> Result<u64> {
    let mut free = 0;
    unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(&windows::core::HSTRING::from(dir), Some(&mut free), None, None)? };
    Ok(free)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_model_is_used_only_when_its_checksum_matches() {
        assert!(parts().iter().all(|p| p.sha256.len() == 64 && p.url.starts_with("https://") && p.bytes > 0));
        // Every language that has a second model gets exactly that one and its detector.
        for language in ["en", "hi", "es", "fr", "de", "it", "pt", "nl", "pl", "ru", "uk"] {
            let second = skyfall_core::VoiceConfig { language: language.into(), ..Default::default() }.second_files();
            let optional: Vec<_> = missing(Path::new("nowhere"), second).into_iter().filter(|p| p.optional).map(|p| p.to).collect();
            assert!(second.map_or(optional.is_empty(), |s| optional == s), "{language}: {optional:?}");
        }
        let dir = std::env::temp_dir().join(format!("skyfall-models-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!complete(&dir));
        let part = |sha: &str| Part { to: "m.onnx".into(), url: "https://invalid.invalid/m.onnx".into(), sha256: sha.into(), bytes: 5, optional: false };
        // The bytes are already there, so no network is used.
        std::fs::write(dir.join("m.onnx.download"), "wrong").unwrap();
        assert!(fetch(&dir, &part("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"), 0).is_err());
        assert!(!dir.join("m.onnx").exists() && !dir.join("m.onnx.download").exists());
        std::fs::write(dir.join("m.onnx.download"), "hello").unwrap();
        fetch(&dir, &part("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"), 0).unwrap();
        assert!(dir.join("m.onnx").exists());
        // "hello" again, packed.
        let packed = [31, 139, 8, 0, 0, 0, 0, 0, 2, 3, 203, 72, 205, 201, 201, 7, 0, 134, 166, 16, 54, 5, 0, 0, 0];
        std::fs::write(dir.join("m.tzf.download"), packed).unwrap();
        fetch(&dir, &Part { to: "m.tzf".into(), url: "https://invalid.invalid/m.tzf.gz".into(), bytes: packed.len() as u64, ..part("c32587980e71266dfdd77e753c31554efcca4cbee4960aa739ee1ade5788bbd0") }, 0).unwrap();
        assert_eq!(std::fs::read(dir.join("m.tzf")).unwrap(), b"hello");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
