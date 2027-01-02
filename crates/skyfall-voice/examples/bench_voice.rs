//! Compares recognisers on this machine. Each model runs in its own child process so its memory is its own.
//!   bench_voice eval <tune|held> <label> [section]  the whole engine on one split
//!   bench_voice say <clip>...                     every event for clips in bench/audio; VOICE=<clip> as after voice training with that one
//!   bench_voice memory                             memory at each stage; WAIT=1 also waits for the second model to unload
//!   bench_voice faint <tune|held> <label> <dBFS>... what quiet noise and distant talk set off
//!   bench_voice second <tune|held>                 false loads of the second model and its delay when it is not loaded
//!   bench_voice decode                             decode time by thread count
//!   bench_voice asr <every-nth-clip> [name]        all candidates found in models/_dl
//!   bench_voice speakers                           speaker check
//!   bench_voice one <dir> <mode> <lang> <n>        one candidate, JSON on stdout
//! Every number goes to bench/voice/results.json. Only `synthetic` clips are synthetic voices; all others are real
//! recordings, of which some conditions (muffled, reverberant, mixed) are processed versions. In `asr`, latency is computed on a virtual real-time clock: audio "arrives" at 1x and each block waits for the previous decode.
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use skyfall_core::{VoiceConfig, VoiceEvent, metrics::summarize};
use skyfall_voice::{UNCERTAIN, VoiceEngine, asr::*, speaker::{Speaker, average, similarity}};
use std::{cell::Cell, collections::BTreeMap, path::{Path, PathBuf}, sync::{Arc, Mutex, OnceLock, Weak, mpsc::{Receiver, channel}}, time::{Duration, Instant}};

#[derive(Deserialize, Clone)]
struct Clip { file: String, set: String, split: String, #[serde(default)] text: String, #[serde(default)] label: String, #[serde(default)] speaker: String, #[serde(default)] said: Vec<(f64, f64, bool, String)> }

fn root() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("../..") }

fn clips() -> Result<Vec<Clip>> {
    let mut all = Vec::new();
    for m in ["manifest.json", "manifest_synthetic.json"] {
        let s = std::fs::read_to_string(root().join("bench/voice").join(m)).context("run fetch_audio.py and synth.ps1 first")?;
        all.extend(serde_json::from_str::<Vec<Clip>>(&s)?);
    }
    Ok(all)
}
fn load(file: &str) -> Result<Vec<f32>> { read_wav(&root().join("bench/audio").join(file)) }

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().replace(['\'', '’'], "").split(|c: char| !(c.is_alphanumeric() || ('\u{900}'..='\u{97f}').contains(&c)))
        .filter(|w| !w.is_empty()).map(String::from).collect()
}
fn errors(r: &[String], h: &[String]) -> usize { strsim::generic_levenshtein(&r.to_vec(), &h.to_vec()) }

/// Pink-ish noise, deterministic. Generated, not recorded.
fn pink(n: usize) -> Vec<f32> {
    let (mut s, mut b) = (0x2545_f491_4f6c_dd1du64, [0f32; 3]);
    (0..n).map(|_| {
        s ^= s << 13; s ^= s >> 7; s ^= s << 17;
        let w = (s >> 40) as f32 / (1u64 << 23) as f32 - 1.0;
        b[0] = 0.99765 * b[0] + w * 0.0990460; b[1] = 0.96300 * b[1] + w * 0.2965164; b[2] = 0.57000 * b[2] + w * 1.0526913;
        (b.iter().sum::<f32>() + w * 0.1848) * 0.1
    }).collect()
}
fn rms(x: &[f32]) -> f32 { (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt() }
fn mix(x: &[f32], noise: &[f32], snr_db: f32) -> Vec<f32> {
    let g = rms(x) / rms(noise).max(1e-6) * 10f32.powf(-snr_db / 20.0);
    x.iter().zip(noise.iter().cycle()).map(|(a, b)| (a + b * g).clamp(-1.0, 1.0)).collect()
}
/// First 20 ms block above 8% of the clip's peak level, in seconds.
fn speech_onset(x: &[f32]) -> f64 {
    let e: Vec<f32> = x.chunks(320).map(rms).collect();
    let t = e.iter().copied().fold(0.0, f32::max) * 0.08;
    e.iter().position(|v| *v > t).unwrap_or(0) as f64 * 0.02
}
fn peak_mb() -> f64 {
    use windows::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
    let mut c = PROCESS_MEMORY_COUNTERS::default();
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32) }.ok().ok();
    c.PeakWorkingSetSize as f64 / 1048576.0
}

/// Resident and private memory of this process now, in MB.
fn memory() -> [f64; 2] {
    use windows::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
    let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = std::mem::size_of_val(&m) as u32;
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut m).cast(), size) }.ok();
    [m.WorkingSetSize, m.PrivateUsage].map(|b| (b as f64 / 1048576.0).round())
}

/// CPU seconds since boot used by the whole machine, available on it, and used by this process.
fn cpu() -> [f64; 3] {
    use windows::Win32::{Foundation::FILETIME, System::Threading::*};
    let s = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7;
    let (mut idle, mut kernel, mut user) = Default::default();
    let (mut a, mut b, mut k, mut u) = Default::default();
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok(); GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u).ok(); }
    let all = s(kernel) + s(user);
    [all - s(idle), all, s(k) + s(u)]
}
/// Percent of the machine that other programs used since this one started.
fn other_load() -> f64 { let (a, b) = (*START, cpu()); (((b[0] - a[0]) - (b[2] - a[2])) / (b[1] - a[1]) * 100.0).round() }
static START: std::sync::LazyLock<[f64; 3]> = std::sync::LazyLock::new(cpu);

#[derive(Default)]
struct Score { words: usize, errors: usize, latin: usize, latin_hit: usize, clips: usize, exact: usize }

fn one(dir: &Path, mode: &str, lang: &str, nth: usize, show: bool) -> Result<Value> {
    let t = Instant::now();
    let lang = (lang != "-").then_some(lang);
    let threads = std::env::var("BENCH_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    let (online, offline) = if mode.starts_with("offline") { (None, Some(Offline::load(dir, 4, lang.unwrap_or(""), mode != "offline")?)) }
        else { (Some(Streaming::load_with(dir, threads, mode != "greedy")?), None) };
    let load_ms = t.elapsed().as_secs_f64() * 1e3;
    let mut vocab: Vec<String> = ["Gmail", "Notepad", "Chrome", "Spotify", "Visual Studio Code", "Rahul", "Mumbai", "Delhi", "kholo", "karo", "ruko", "kam", "volume", "Photoshop", "Slack", "Calendar", "Discord", "Paytm", "Zomato", "Blender", "Excel", "PowerPoint"].map(String::from).to_vec();
    // The names of the installed apps, as the real runtime sends them.
    fn apps(dir: &Path, out: &mut Vec<String>) {
        for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if p.is_dir() { apps(&p, out) } else if p.extension().is_some_and(|e| e == "lnk") { out.extend(p.file_stem().map(|s| s.to_string_lossy().into_owned())) }
        }
    }
    for root in ["ProgramData", "APPDATA"] { if let Some(d) = std::env::var_os(root) { apps(&Path::new(&d).join("Microsoft/Windows/Start Menu/Programs"), &mut vocab) } }
    let hot = match (&online, &offline) {
        (Some(m), _) if mode == "hotwords" => m.hotwords(&vocab),
        (_, Some(m)) if mode == "offline-hotwords" => m.hotwords(&vocab),
        _ => String::new(),
    };
    let mut score: BTreeMap<String, Score> = BTreeMap::new();
    let (mut first, mut flush, mut audio_s, mut busy_s) = (vec![], vec![], 0.0, 0.0);
    let (mut right, mut wrong) = (vec![], vec![]);
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut jobs = Vec::new();
    for c in clips()?.into_iter().filter(|c| c.set == "hinglish" && c.split == "tune" || c.set == "indian_english" && c.split == "tune" || c.set == "synthetic") {
        let k = seen.entry(c.set.clone()).or_default(); *k += 1;
        if !(*k - 1).is_multiple_of(nth) { continue }
        let x = load(&c.file)?;
        if c.set == "indian_english" {
            for snr in [10.0, 5.0] { jobs.push((format!("{}+pink_{snr}dB", c.set), c.clone(), mix(&x, &pink(x.len()), snr))) }
            jobs.push((format!("{}_quiet_-30dB", c.set), c.clone(), x.iter().map(|v| v * 0.0316).collect()));
        }
        jobs.push((c.set.clone(), c, x));
    }
    for (set, c, x) in jobs {
        let on = speech_onset(&x);
        let hyp = if let Some(r) = &online {
            let mut s = r.stream(&hot, lang);
            let (mut clock, mut seen) = (0f64, false);
            for (i, b) in x.chunks(512).enumerate() {
                let arrives = ((i + 1) * 512) as f64 / 16e3;
                let t = Instant::now();
                let decoded = s.accept(b);
                let cost = t.elapsed().as_secs_f64();
                busy_s += cost;
                clock = clock.max(arrives) + cost;
                if decoded && !seen && !s.hypothesis().text.is_empty() { seen = true; if show { eprintln!("first {:.0} ms", (clock - on) * 1e3) } first.push((clock - on) * 1e3) }
            }
            let t = Instant::now();
            let h = s.finish();
            flush.push(t.elapsed().as_secs_f64() * 1e3);
            busy_s += t.elapsed().as_secs_f64();
            h
        } else {
            let t = Instant::now();
            let h = offline.as_ref().unwrap().decode(&x, &hot);
            flush.push(t.elapsed().as_secs_f64() * 1e3);
            busy_s += t.elapsed().as_secs_f64();
            h
        };
        audio_s += x.len() as f64 / 16e3;
        let (r, h) = (words(&c.text), words(&hyp.text));
        let e = errors(&r, &h);
        if show { eprintln!("{set} {:.2} | {} | {}", hyp.confidence, c.text, hyp.text) }
        if e == 0 { right.push(hyp.confidence as f64) } else { wrong.push(hyp.confidence as f64) }
        let s = score.entry(set).or_default();
        s.clips += 1; s.words += r.len(); s.errors += e; s.exact += (r.concat() == h.concat()) as usize;
        for w in r.iter().filter(|w| w.is_ascii()) { s.latin += 1; s.latin_hit += h.contains(w) as usize; }
    }
    let sets: BTreeMap<_, _> = score.into_iter().map(|(k, s)| (k, json!({ "clips": s.clips, "wer": s.errors as f64 / s.words.max(1) as f64,
        "exact": s.exact as f64 / s.clips as f64, "english_word_recall": s.latin_hit as f64 / s.latin.max(1) as f64 }))).collect();
    Ok(json!({ "model": dir.file_name().unwrap().to_string_lossy(), "mode": mode, "threads": if mode.starts_with("offline") { 4 } else { threads }, "language": lang, "cpu_percent_used_by_other_programs": other_load(), "hotwords": if hot.is_empty() { 0 } else { hot.split('/').count() }, "load_ms": load_ms, "rtf": busy_s / audio_s,
        "first_partial_after_speech_onset": summarize("ms", first), "final_flush": summarize("ms", flush), "peak_ram_mb": peak_mb(),
        "confidence_when_right": summarize("p", right), "confidence_when_wrong": summarize("p", wrong), "sets": sets }))
}

fn asr(nth: &str, only: &str) -> Result<()> {
    let dl = root().join("models/_dl");
    let mut out: Vec<Value> = results().get("asr").and_then(|v| v.as_array().cloned()).unwrap_or_default();
    for (key, mode, lang) in [("kroko", "greedy", "-"), ("kroko", "beam", "-"), ("kroko", "hotwords", "-"), ("fast-conformer", "greedy", "-"), ("fast-conformer", "hotwords", "-"),
        ("nemotron-speech-streaming-en", "greedy", "-"), ("streaming-0.6b-160ms", "greedy", "auto"), ("streaming-0.6b-560ms", "greedy", "auto"),
        ("tdt-0.6b-v2", "offline", "-"), ("tdt-0.6b-v3", "offline", "-"), ("tdt-0.6b-v3", "offline-hotwords", "-"), ("whisper-turbo", "offline", "en")] {
        if !format!("{key} {mode} {lang}").contains(only) { continue }
        let Some(outer) = std::fs::read_dir(&dl)?.flatten().map(|e| e.path()).find(|p| p.to_string_lossy().contains(key)) else { eprintln!("skip {key}: not downloaded"); continue };
        let dir = outer.join(outer.file_name().unwrap());
        // Whisper is far slower than the rest, so it gets fewer clips; the count is in the results.
        let n = if key == "whisper-turbo" { (nth.parse::<usize>()? * 3).to_string() } else { nth.to_owned() };
        let o = std::process::Command::new(std::env::current_exe()?).args(["one"]).arg(&dir).args([mode, lang, &n]).stderr(std::process::Stdio::inherit()).output()?;
        if !o.status.success() { eprintln!("{key} {mode} failed: {}", o.status); continue }
        let v: Value = serde_json::from_slice(&o.stdout)?;
        println!("{key} {mode} {lang}: load {:.0} ms, rtf {:.3}, first p50/p95 {:.0}/{:.0}, flush p50/p95 {:.0}/{:.0}, ram {:.0}", v["load_ms"].as_f64().unwrap(), v["rtf"].as_f64().unwrap(),
            v["first_partial_after_speech_onset"]["p50_ms"].as_f64().unwrap(), v["first_partial_after_speech_onset"]["p95_ms"].as_f64().unwrap(), v["final_flush"]["p50_ms"].as_f64().unwrap(), v["final_flush"]["p95_ms"].as_f64().unwrap(), v["peak_ram_mb"].as_f64().unwrap());
        for (k, s) in v["sets"].as_object().unwrap() { println!("    {k:42} n={:<3} wer {:.3} exact {:.2} en-recall {:.2}", s["clips"], s["wer"].as_f64().unwrap(), s["exact"].as_f64().unwrap(), s["english_word_recall"].as_f64().unwrap()) }
        out.retain(|o| ["model", "mode", "threads", "language"].iter().any(|k| o[k] != v[k]));
        out.push(v);
        save("asr", json!(out))?;
    }
    Ok(())
}

fn results() -> Value {
    std::fs::read_to_string(root().join("bench/voice/results.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}))
}
/// Fixed so that runs can be compared; the real runtime sends the installed apps.
const VOCABULARY: &[&str] = &["Chrome", "Gmail", "Notepad", "Spotify", "WhatsApp", "YouTube", "Visual Studio Code", "Calculator", "Bluetooth", "Settings", "File Explorer", "Microsoft Edge", "Outlook",
    "Excel", "PowerPoint", "Word", "Teams", "Slack", "Discord", "Zoom", "Photoshop", "Premiere Pro", "Blender", "OBS Studio", "Steam", "VLC", "Telegram", "Paint", "Snipping Tool", "Terminal", "Rahul", "Priya"];

struct Rig { engine: Arc<VoiceEngine>, complete: Arc<Mutex<String>>, events: Receiver<(Instant, VoiceEvent)>, fed: Cell<usize>, levels: Cell<usize> }
type Events = Vec<(Instant, VoiceEvent)>;

impl Rig {
    fn new() -> Result<Self> {
        let (tx, events) = channel();
        let model_dir = root().join("models").to_string_lossy().into_owned();
        // `complete` stands in for the runtime: once a partial equals it, the engine is told that the command is complete.
        let complete = Arc::new(Mutex::new(String::from("-")));
        let (me, want) = (Arc::new(OnceLock::<Weak<VoiceEngine>>::new()), complete.clone());
        let handle = me.clone();
        let engine = Arc::new(VoiceEngine::start(VoiceConfig { model_dir, ..Default::default() }, move |e| {
            let now = Instant::now();
            if let (VoiceEvent::Partial { text, .. }, Some(v)) = (&e, handle.get().and_then(Weak::upgrade)) && words(text).concat() == *want.lock().unwrap() { v.set_endpoint_hint(true) }
            let _ = tx.send((now, e));
        })?);
        let _ = me.set(Arc::downgrade(&engine));
        loop {
            match events.recv_timeout(Duration::from_secs(120))?.1 { VoiceEvent::Ready => break, VoiceEvent::Error { message } => anyhow::bail!(message), _ => {} }
        }
        engine.set_vocabulary(VOCABULARY.iter().map(|s| s.to_string()).collect());
        Ok(Self { engine, complete, events, fed: 0.into(), levels: 0.into() })
    }
    /// Plays a clip between quiet room noise and waits for everything that follows, the second opinion included.
    /// Returns the time at which the clip began.
    fn play(&self, x: &[f32], speakers: Option<&[f32]>, realtime: bool) -> (Instant, Events) {
        let room = |n: usize| pink(n).into_iter().map(|v| v * 0.002).collect::<Vec<_>>();
        let start = Instant::now();
        let (before, after) = (if realtime { 4800 } else { 8000 }, 24000);
        self.engine.feed(&room(before), None, realtime);
        self.engine.feed(x, speakers, realtime);
        self.engine.feed(&room(after), None, realtime);
        self.engine.feed(&vec![0.0; 16000], None, false);
        self.fed.set(self.fed.get() + before + x.len() + after + 16000);
        let mut out = Events::new();
        loop {
            // Every 512 samples yield one level, so counting them tells when the pipeline has caught up.
            let caught_up = self.levels.get() + 6 >= self.fed.get() / 512;
            let waiting = match out.iter().rev().find(|(_, e)| !matches!(e, VoiceEvent::Partial { .. } | VoiceEvent::Interruption { .. })) {
                Some((_, VoiceEvent::SpeechStart { .. })) => true,
                Some((_, VoiceEvent::Final { confidence, secondary: false, .. })) => *confidence < UNCERTAIN,
                _ => false,
            };
            if caught_up && !waiting { break }
            match self.events.recv_timeout(Duration::from_secs(15)) {
                Ok((_, VoiceEvent::Level { .. })) => self.levels.set(self.levels.get() + 1),
                Ok(e) => out.push(e),
                Err(_) => { eprintln!("no end of utterance: {:?}", out.last()); break }
            }
        }
        (start + Duration::from_secs_f64(before as f64 / 16e3), out)
    }
    /// Lets the engine hear how loud its user normally speaks.
    fn calibrate(&self, clips: &[Clip]) -> Result<()> {
        self.engine.set_busy(false);
        for c in clips.iter().filter(|c| c.set == "indian_english").take(3) { self.play(&load(&c.file)?, None, false); }
        Ok(())
    }
}

/// What the runtime would act on: finals of one clip, where a second opinion replaces the first.
fn answer(ev: &Events) -> String {
    let mut by = BTreeMap::new();
    for (_, e) in ev { if let VoiceEvent::Final { utterance, text, .. } = e { by.insert(*utterance, text.clone()); } }
    by.into_values().collect::<Vec<_>>().join(" ")
}
fn first(ev: &Events, f: fn(&VoiceEvent) -> bool) -> Option<Instant> { ev.iter().find(|(_, e)| f(e)).map(|e| e.0) }
fn started(ev: &Events) -> Option<Instant> { first(ev, |e| matches!(e, VoiceEvent::SpeechStart { .. })) }
fn interrupted(ev: &Events) -> Option<Instant> { first(ev, |e| matches!(e, VoiceEvent::Interruption { .. })) }

/// Consonant skeleton, so that "tutorial" equals "\u{91f}\u{94d}\u{92f}\u{942}\u{91f}\u{94b}\u{930}\u{93f}\u{92f}\u{932}": Hinglish has no fixed script or spelling.
fn sound(word: &str) -> String {
    let latin: String = word.chars().map(|c| match c {
        'क' | 'ख' | 'q' => "k", 'ग' | 'घ' => "g", 'च' | 'छ' => "c", 'ज' | 'झ' => "j", 'ट' | 'ठ' | 'त' | 'थ' => "t", 'ड' | 'ढ' | 'द' | 'ध' => "d", 'र' | 'ऋ' | 'ृ' => "r",
        'ण' | 'न' | 'ङ' | 'ञ' | 'ं' | 'ँ' => "n", 'य' => "y", 'ह' => "h", 'प' => "p", 'फ' => "f", 'ब' | 'भ' => "b", 'म' => "m", 'ल' | 'ळ' => "l", 'व' | 'w' => "v", 'श' | 'ष' | 'स' => "s", 'z' => "j", 'x' => "ks",
        'अ' | 'आ' | 'इ' | 'ई' | 'उ' | 'ऊ' | 'ए' | 'ऐ' | 'ओ' | 'औ' | 'ऑ' => "a",
        'a'..='z' | '0'..='9' => return c.to_string(), _ => "",
    }.to_owned()).collect();
    let latin = latin.replace("ph", "f").replace("ch", "\u{1}").replace("ce", "s").replace("ci", "s").replace(['c', '\u{1}'], "k");
    let mut out = String::new();
    for (i, c) in latin.chars().enumerate() { if (i == 0 || !"aeiouyh".contains(c)) && !out.ends_with(c) { out.push(if "aeiouyh".contains(c) { 'a' } else { c }) } }
    out
}

fn low_pass(x: &[f32], hz: f32) -> Vec<f32> {
    let mut y = x.to_vec();
    for q in [0.5412, 1.3066] {
        let w = std::f32::consts::TAU * hz / 16e3;
        let (a, c) = (w.sin() / (2.0 * q), w.cos());
        let (b0, b1, a0, a1, a2) = ((1.0 - c) / 2.0, 1.0 - c, 1.0 + a, -2.0 * c, 1.0 - a);
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for v in &mut y {
            let o = (b0 * *v + b1 * x1 + b0 * x2 - a1 * y1 - a2 * y2) / a0;
            (x2, x1, y2, y1) = (x1, *v, y1, o);
            *v = o;
        }
    }
    y
}
/// A hard room: 0.6 s decay, reflections as strong as the direct sound.
fn reverb(x: &[f32]) -> Vec<f32> {
    let taps: Vec<(usize, f32)> = pink(600).iter().enumerate().map(|(i, r)| { let t = i * 16 + (r.abs() * 1e4) as usize % 16 + 80; (t, r.signum() * 0.09 * 10f32.powf(-3.0 * t as f32 / 9600.0)) }).collect();
    (0..x.len() + 4800).map(|i| x.get(i).unwrap_or(&0.0) + taps.iter().filter_map(|(t, g)| Some(x.get(i.checked_sub(*t)?)? * g)).sum::<f32>()).collect()
}
fn gain(x: &[f32], db: f32) -> Vec<f32> { x.iter().map(|v| v * 10f32.powf(db / 20.0)).collect() }

/// `ONLY=muffled,real_stop` keeps a run to the sounds with one of these in their name.
fn chosen(name: &str) -> bool { std::env::var("ONLY").map_or(true, |v| v.split(',').any(|o| name.contains(o))) }

/// Recognition through the whole engine. Fed faster than real time, at low priority.
fn quality(rig: &Rig, all: &[Clip]) -> Result<Value> {
    let of = |set: &str| all.iter().filter(|c| c.set == set).cloned().collect::<Vec<_>>();
    let (english, noise) = (of("indian_english"), all.iter().filter(|c| ["fan", "typing"].contains(&c.label.as_str())).map(|c| load(&c.file)).collect::<Result<Vec<_>>>()?);
    rig.calibrate(all)?;
    let mut out = serde_json::Map::new();
    for (set, how, count) in [("indian_english", "clean", 24), ("indian_english", "muffled", 12), ("indian_english", "reverberant", 8), ("indian_english", "noise_10dB", 8), ("indian_english", "noise_5dB", 8),
        ("indian_english", "incomplete", 8), ("indian_english", "restarted", 8), ("indian_english", "over_talk_-10dB", 8), ("hinglish", "clean", 15), ("hinglish", "muffled", 8), ("real_stop", "clean", 12), ("real_word", "clean", 12),
        ("real_word", "muffled", 12), ("real_word", "noise_10dB", 12), ("synthetic", "clean", 32)] {
        if !chosen(&format!("{set} {how}")) { continue }
        let clips = of(set);
        let step = (clips.len() / count).max(1);
        let (mut n, mut total, mut wrong, mut wrong_sound, mut silent, mut exact) = (0, 0, 0, 0, 0, 0);
        for (i, c) in clips.iter().step_by(step).take(count).enumerate() {
            let x = load(&c.file)?;
            let other = || { let o = english.iter().filter(|o| o.speaker != c.speaker).nth(i).unwrap(); load(&o.file) };
            let y = match how {
                "clean" => x,
                "muffled" => gain(&low_pass(&x, 1000.0), -20.0),
                "reverberant" => reverb(&x),
                "noise_10dB" => mix(&x, &noise[i % noise.len()], 10.0),
                "noise_5dB" => mix(&x, &noise[i % noise.len()], 5.0),
                "incomplete" => x[..x.len() * 55 / 100].to_vec(),
                "restarted" => { let on = (speech_onset(&x) * 16e3) as usize; [&x[..on + 12000], &[0.0; 5600][..], &x[on..]].concat() }
                "over_talk_-10dB" => mix(&x, &other()?, 10.0),
                _ => mix(&x, &other()?, 20.0),
            };
            let got = answer(&rig.play(&y, None, false).1);
            let (r, h) = (words(&c.text), words(&got));
            let count = |r: &[String], h: &[String]| match how {
                // Nobody knows which word the cut went through, so the best matching beginning of the sentence counts.
                "incomplete" => (0..=r.len()).map(|k| (errors(&r[..k], h), k)).min().unwrap(),
                "restarted" => ((0..=h.len()).map(|k| errors(r, &h[k..])).min().unwrap(), r.len()),
                _ => (errors(r, h), r.len()),
            };
            let (e, len) = count(&r, &h);
            let s = |v: &[String]| v.iter().map(|w| sound(w)).collect::<Vec<_>>();
            wrong_sound += count(&s(&r), &s(&h)).0;
            n += 1; total += len.max(1); wrong += e; silent += h.is_empty() as usize; exact += (e == 0) as usize;
            if e > 0 && c.split == "tune" { eprintln!("{set} {how} | {} | {got}", c.text) }
        }
        let v = json!({ "clips": n, "wer": round(wrong as f64 / total as f64), "wer_by_sound": round(wrong_sound as f64 / total as f64), "all_words_right": exact, "nothing_recognised": silent });
        println!("  {set} {how}: {v}");
        out.insert(format!("{set} {how}"), v);
    }
    Ok(out.into())
}
fn round(v: f64) -> f64 { (v * 1000.0).round() / 1000.0 }

/// Milliseconds from the true onset (or end) of the sound, fed in real time.
fn latency(rig: &Rig, all: &[Clip], rounds: usize) -> Result<Value> {
    let mut m: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut missed: BTreeMap<String, usize> = BTreeMap::new();
    let mut per_round: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    rig.calibrate(all)?;
    for _ in 0..rounds {
        let mut now: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for (set, busy, count) in [("real_stop", true, 16), ("real_word", false, 12), ("indian_english", false, 8), ("synthetic", false, 10)] {
            rig.engine.set_busy(busy);
            let clips: Vec<_> = all.iter().filter(|c| c.set == set).collect();
            for c in clips.iter().step_by((clips.len() / count).max(1)).take(count) {
                let x = load(&c.file)?;
                *rig.complete.lock().unwrap() = words(&c.text).concat();
                let (start, ev) = rig.play(&x, None, true);
                let on = start + Duration::from_secs_f64(speech_onset(&x));
                let mut add = |what: &str, t: Option<f64>| match t { Some(t) => now.entry(format!("{set} {what}")).or_default().push(t), None => *missed.entry(format!("{set} {what}")).or_default() += 1 };
                let since = |t: Instant| if t > on { (t - on).as_secs_f64() * 1e3 } else { -((on - t).as_secs_f64() * 1e3) };
                add("speech_start", started(&ev).map(since));
                if busy { add("interruption", interrupted(&ev).map(since)) } else {
                    let partial = ev.iter().find_map(|(t, e)| match e { VoiceEvent::Partial { audio_lag_ms, .. } => Some((since(*t), f64::from(*audio_lag_ms))), _ => None });
                    add("first_partial", partial.map(|p| p.0));
                    add("first_partial_queue_and_decode", partial.map(|p| p.1));
                    let right = |e: &VoiceEvent| match e { VoiceEvent::Final { text, since_speech_end_ms, secondary: false, .. } if words(text) == words(&c.text) => Some(f64::from(*since_speech_end_ms)), _ => None };
                    // Only finals that the hint applied to; a misheard command never gets one.
                    if let Some(v) = ev.iter().find_map(|(_, e)| right(e)) { add("final_after_end_complete", Some(v)) }
                }
            }
        }
        *rig.complete.lock().unwrap() = "-".into();
        for (k, v) in now { per_round.entry(k.clone()).or_default().push(summarize("", v.iter().copied()).p50_ms); m.entry(k).or_default().extend(v) }
    }
    let out: serde_json::Map<_, _> = m.into_iter().map(|(k, v)| { let s = summarize("", v); let v = json!({ "n": s.count, "p50": s.p50_ms.round(), "p95": s.p95_ms.round(), "p99": s.p99_ms.round(), "median_of_each_round": per_round[&k].iter().map(|v| v.round()).collect::<Vec<_>>(), "missed": missed.get(&k).unwrap_or(&0) }); println!("  {k}: {v}"); (k, v) }).collect();
    Ok(out.into())
}

/// What is said into a running task, in real time and from the true onset: a stop, a correction, or words that only sound like a stop.
/// `held`: the task pauses until the end of the sentence. `stopped`: the app would end or pause it for good.
fn stops(rig: &Rig, all: &[Clip]) -> Result<Value> {
    use {skyfall_brain::{Brain, Input, MemorySnapshot, Recent}, skyfall_core::{Control, DesktopContext, Resolution}};
    rig.calibrate(all)?;
    rig.engine.set_busy(true);
    let (brain, ctx, recent) = (Brain::new(&MemorySnapshot::default()), DesktopContext::default(), Recent::default());
    let stop = |e: &VoiceEvent| matches!(e, VoiceEvent::Final { text, .. } if matches!(brain.resolve(&Input { text, alternatives: &[], partial: false, asr_confidence: 1.0, ctx: &ctx, recent: &recent }), Resolution::Control { control: Control::Stop | Control::Pause }));
    let mut by: BTreeMap<&str, (usize, usize, [Vec<f64>; 3])> = BTreeMap::new();
    for (n, c) in all.iter().enumerate() {
        let line: usize = c.file.trim_end_matches(".wav").rsplit('_').next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let kind = match c.set.as_str() { "real_stop" => "stop, real", "stops" if line < 10 => "stop, synthetic", "stops" if line < 15 => "correction, synthetic", "stops" => "no stop, synthetic", "real_word" if n % 2 == 0 => "no stop, real words", "indian_english" if n % 2 == 0 => "no stop, real sentences", _ => continue };
        let x = load(&c.file)?;
        let (start, ev) = rig.play(&x, None, true);
        let on = start + Duration::from_secs_f64(speech_onset(&x));
        let t = [started(&ev), interrupted(&ev), ev.iter().find(|(_, e)| stop(e)).map(|e| e.0)].map(|t| t.map(|t| t.saturating_duration_since(on).as_secs_f64() * 1e3));
        let g = by.entry(kind).or_default();
        g.0 += 1;
        for (all, t) in g.2.iter_mut().zip(t) { all.extend(t) }
        g.1 += answer(&ev).is_empty() as usize;
        eprintln!("{kind} | {} | {} | {:?} | {}", c.file, c.text, t.map(|t| t.map(f64::round)), answer(&ev));
    }
    let out: serde_json::Map<_, _> = by.into_iter().map(|(k, (n, silent, t))| {
        let row = |t: &[f64]| { let s = summarize("", t.iter().copied()); json!({ "n": t.len(), "p50": s.p50_ms.round(), "p95": s.p95_ms.round() }) };
        let v = json!({ "clips": n, "no_words": silent, "speech_start": row(&t[0]), "held": row(&t[1]), "stopped": row(&t[2]) });
        println!("  {k}: {v}");
        (k.to_owned(), v)
    }).collect();
    Ok(out.into())
}

/// Sounds that must not interrupt a running task, and "stop" said over background talk, which must.
fn rejection(rig: &Rig, all: &[Clip]) -> Result<Value> {
    rig.calibrate(all)?;
    rig.engine.set_busy(true);
    let english: Vec<_> = all.iter().filter(|c| c.set == "indian_english").collect();
    let user = rms(&load(&english[0].file)?);
    let mut sounds: Vec<(String, Vec<f32>)> = all.iter().filter(|c| c.set == "noise").map(|c| Ok((c.label.clone(), load(&c.file)?))).collect::<Result<_>>()?;
    for (i, db) in [-10.0, -15.0, -20.0].into_iter().enumerate() {
        for c in english.iter().rev().skip(i).step_by(3).take(8) { let x = load(&c.file)?; let level = user / rms(&x); sounds.push((format!("background_talk_{db}dB"), gain(&x, db).iter().map(|v| v * level).collect())) }
    }
    let mut by: BTreeMap<String, [usize; 3]> = BTreeMap::new();
    let mut freeze = vec![];
    // With nothing running, any of these sounds that yields a Final would be taken for a command.
    rig.engine.set_busy(false);
    let mut false_commands = 0;
    for (label, x) in sounds.iter().filter(|s| !s.0.starts_with("background")) {
        let got = answer(&rig.play(x, None, false).1);
        if !got.is_empty() { false_commands += 1; if english[0].split == "tune" { eprintln!("false command from {label}: {got}") } }
    }
    rig.engine.set_busy(true);
    for (label, x) in sounds {
        let (_, ev) = rig.play(&x, None, false);
        let s = by.entry(label.clone()).or_default();
        s[0] += 1; s[1] += started(&ev).is_some() as usize; s[2] += interrupted(&ev).is_some() as usize;
        if interrupted(&ev).is_some() && english[0].split == "tune" { eprintln!("interrupted by {label}: {:?}", ev.iter().map(|e| &e.1).collect::<Vec<_>>()) }
        // The runtime holds its task between these two events, so once per sound that opened the detector.
        if started(&ev).is_some() && interrupted(&ev).is_none() && freeze.len() < 10 {
            let ev = rig.play(&x, None, true).1;
            if let (Some(a), Some(b)) = (started(&ev), first(&ev, |e| matches!(e, VoiceEvent::Rejected { .. }))) { freeze.push((b - a).as_secs_f64() * 1e3) }
        }
    }
    let (mut n, mut heard) = (0, 0);
    for (i, c) in all.iter().filter(|c| c.set == "real_stop").take(16).enumerate() {
        let x = load(&c.file)?;
        let talk = load(&english[i % english.len()].file)?;
        n += 1; heard += interrupted(&rig.play(&mix(&x, &talk[4000..], 10.0), None, false).1).is_some() as usize;
    }
    let sum = |i: usize| by.values().map(|v| v[i]).sum::<usize>();
    let out = json!({ "clips": sum(0), "speech_start": sum(1), "interruptions": sum(2), "false_commands_when_idle": false_commands, "hold_until_rejected_ms": summarize("ms", freeze), "stop_over_talk_-10dB": { "clips": n, "heard": heard },
        "by_sound": (by.iter().map(|(k, v)| (k.clone(), json!({ "clips": v[0], "speech_start": v[1], "interruptions": v[2] }))).collect::<BTreeMap<_, _>>()) });
    println!("  {out}");
    Ok(out)
}

/// A video plays on the speakers; the microphone hears it quieter, late and with a little room noise. Simulated echo path.
fn video(rig: &Rig, all: &[Clip]) -> Result<Value> {
    rig.engine.set_busy(true);
    let stops: Vec<Vec<f32>> = all.iter().filter(|c| c.set == "real_stop").take(8).map(|c| load(&c.file)).collect::<Result<_>>()?;
    let (mut n, mut leaked, mut heard) = (0, 0, 0);
    for (c, u) in all.iter().filter(|c| c.set == "indian_english").step_by(3).zip(&stops) {
        let x = load(&c.file)?;
        let echo: Vec<f32> = (0..x.len()).map(|i| 0.3 * i.checked_sub(1280).map_or(0.0, |j| x[j]) + 0.1 * i.checked_sub(2100).map_or(0.0, |j| x[j])).zip(pink(x.len())).map(|(a, b)| a + b * 0.003).collect();
        n += 1;
        leaked += interrupted(&rig.play(&echo, Some(&x), true).1).is_some() as usize;
        let level = rms(&x) / rms(u);
        let both: Vec<f32> = echo.iter().enumerate().map(|(i, v)| v + i.checked_sub(9600).and_then(|j| u.get(j)).unwrap_or(&0.0) * level).collect();
        heard += interrupted(&rig.play(&both, Some(&x), true).1).is_some() as usize;
    }
    let out = json!({ "clips": n, "false_interruptions": leaked, "stop_said_over_it_heard": heard });
    println!("  {out}");
    Ok(out)
}

/// Free conversation in real time: how long after a word was finished does a Partial show it for good, together with every
/// word before it? That is the earliest moment at which an action may start. `confirmed` is the reading after that one.
fn flow(rig: &Rig, all: &[Clip]) -> Result<Value> {
    rig.engine.set_busy(false);
    const SECONDS: usize = 75;
    let (mut shown, mut confirmed, mut by_final) = (vec![], vec![], 0);
    // Words that stood in some reading, and those of them seen in two readings in a row; and how many were not in the Final.
    let (mut runs, mut lost, mut twice, mut twice_lost) = (0, 0, 0, 0);
    let (mut total, mut wrong) = (0, 0);
    for c in all.iter().filter(|c| c.set == "meeting") {
        let x = load(&c.file)?;
        let inside = |b: usize| c.said.iter().filter(move |w| w.0 > b as f64 && w.1 < (b + SECONDS) as f64);
        let begin = (0..400).step_by(5).max_by_key(|b| inside(*b).count()).unwrap();
        while rig.events.try_recv().is_ok() {}
        let start = Instant::now();
        rig.engine.feed(&x[begin * 16000..][..SECONDS * 16000], None, true);
        rig.engine.feed(&[0.0; 40000], None, true);
        // Per utterance: its readings, the Final last, and whether there was one.
        type Readings = Vec<(Instant, Vec<String>)>;
        let mut turns: BTreeMap<u64, (Readings, bool)> = BTreeMap::new();
        while let Ok((t, e)) = rig.events.recv_timeout(Duration::from_secs(3)) {
            match e {
                VoiceEvent::Partial { utterance, text, .. } => turns.entry(utterance).or_default().0.push((t, words(&text))),
                VoiceEvent::Final { utterance, text, .. } => { let u = turns.entry(utterance).or_default(); if !u.1 { u.1 = true; u.0.push((t, words(&text))) } }
                VoiceEvent::Level { .. } if t.elapsed() > Duration::from_secs(3) => break,
                _ => {}
            }
        }
        rig.fed.set(0); rig.levels.set(0);
        let said: Vec<(f64, String)> = inside(begin).flat_map(|w| words(&w.3).into_iter().map(|t| (w.1 - begin as f64, t))).collect();
        let speech = |v: Vec<String>| v.into_iter().filter(|w| !["um", "uh", "mm", "hmm", "ah", "mmhmm"].contains(&w.as_str())).collect::<Vec<_>>();
        let reference = speech(said.iter().map(|w| w.1.clone()).collect());
        total += reference.len();
        wrong += errors(&reference, &speech(turns.values().filter(|u| u.1).flat_map(|u| u.0.last().unwrap().1.clone()).collect()));
        let mut from = 0;
        for (readings, _) in turns.values().filter(|u| u.1) {
            let (over, last) = readings.last().unwrap();
            let same = |k: usize, j: usize| readings[k].1.get(..=j) == Some(&last[..=j]);
            for (j, word) in last.iter().enumerate() {
                let k = (0..readings.len()).rev().take_while(|k| same(*k, j)).last().unwrap();
                // The same word in the transcript, not later than it was shown.
                let at = |t: Instant| (t - start).as_secs_f64();
                let Some(i) = (from..said.len()).take_while(|i| said[*i].0 < at(*over)).find(|i| said[*i].1 == *word && at(*over) - said[*i].0 < 30.0 && *i < from + 6) else { continue };
                from = i + 1;
                shown.push((at(readings[k].0) - said[i].0) * 1e3);
                confirmed.push((at(readings.get(k + 1).unwrap_or(&readings[k]).0) - said[i].0) * 1e3);
                by_final += (k + 1 == readings.len()) as usize;
            }
            for j in 0..readings.iter().map(|r| r.1.len()).max().unwrap_or(0) {
                let mut k = 0;
                while k < readings.len() {
                    let Some(w) = readings[k].1.get(j) else { k += 1; continue };
                    let n = readings[k..].iter().take_while(|r| r.1.get(j) == Some(w)).count();
                    let gone = k + n < readings.len();
                    runs += 1; lost += gone as usize; twice += (n > 1) as usize; twice_lost += (n > 1 && gone) as usize;
                    k += n;
                }
            }
        }
    }
    let p = |v: Vec<f64>| { let s = summarize("", v); json!({ "n": s.count, "p50": s.p50_ms.round(), "p95": s.p95_ms.round(), "p99": s.p99_ms.round() }) };
    let share = |a: usize, b: usize| round(a as f64 / b.max(1) as f64);
    let v = json!({ "word_end_to_shown_for_good_ms": p(shown), "word_end_to_confirmed_ms": p(confirmed), "only_in_the_final": by_final, "shown_words_changed_later": share(lost, runs),
        "words_in_two_readings_changed_later": share(twice_lost, twice), "wer_without_fillers": share(wrong, total), "words": total });
    println!("  {v}");
    Ok(v)
}

/// Free conversation: how often does a pause in mid-sentence get taken for the end? Nobody was cut off when the last word
/// closed a sentence or the speaker then stays silent for two seconds. WINDOW=120 takes only that many seconds of each recording.
fn cutoff(rig: &Rig, all: &[Clip]) -> Result<Value> {
    rig.engine.set_busy(false);
    let (mut turns, mut cut, mut cut_punctuated, mut sentence_ends) = (0, 0, 0, 0);
    let mut waited = vec![];
    let window: f64 = std::env::var("WINDOW").map_or(f64::MAX, |v| v.parse().unwrap());
    for (i, c) in all.iter().filter(|c| c.set == "meeting").enumerate() {
        let (mut c, mut x) = (c.clone(), load(&c.file)?);
        let from = (x.len() as f64 / 16e3 - window).max(0.0) * ((0.37 + 0.31 * i as f64) % 1.0);
        x = x.into_iter().skip((from * 16e3) as usize).take((window * 16e3) as usize).collect();
        c.said.retain(|w| w.0 >= from && w.0 < from + window);
        c.said.iter_mut().for_each(|w| (w.0, w.1) = (w.0 - from, w.1 - from));
        while rig.events.try_recv().is_ok() {}
        rig.engine.feed(&x, None, false);
        rig.engine.feed(&vec![0.0; 32000], None, false);
        rig.fed.set(0); rig.levels.set(0);
        let (mut frames, total) = (0, (x.len() + 32000) / 512);
        while frames + 6 < total {
            match rig.events.recv_timeout(Duration::from_secs(60))?.1 {
                VoiceEvent::Level { .. } => frames += 1,
                VoiceEvent::Final { text, secondary: false, .. } => {
                    let now = frames as f64 * 0.032;
                    let Some(i) = c.said.iter().rposition(|w| w.0 < now - 0.2) else { continue };
                    turns += 1;
                    waited.push((now - c.said[i].1) * 1e3);
                    sentence_ends += c.said[i].2 as usize;
                    if c.said.get(i + 1).is_some_and(|w| w.0 - now < 2.0) && !c.said[i].2 {
                        cut += 1; cut_punctuated += text.trim_end().ends_with(['.', '?', '!']) as usize;
                        if c.split == "tune" { eprintln!("cut {:.0} ms after the word at {now:.1} s, resumed {:.2} s later: ...{}", (now - c.said[i].1) * 1e3, c.said[i + 1].0 - now, text.chars().rev().take(60).collect::<Vec<_>>().into_iter().rev().collect::<String>()) }
                    }
                }
                _ => {}
            }
        }
    }
    let v = json!({ "turns_ended": turns, "after_a_finished_sentence": sentence_ends, "cut_off_mid_sentence": cut, "cut_off_share": round(cut as f64 / f64::from(turns).max(1.0)), "cut_off_after_punctuation": cut_punctuated, "end_after_last_word_ms": summarize("ms", waited) });
    println!("  {v}");
    Ok(v)
}

/// The second model starts unloaded for every clip: how often English loads it, and how late the first Hinglish command is.
fn second(split: &str) -> Result<()> {
    let rig = Rig::new()?;
    priority(false);
    let base = memory()[1];
    let config = |on| VoiceConfig { model_dir: root().join("models").to_string_lossy().into_owned(), secondary_enabled: on, ..Default::default() };
    let all = clips()?;
    let of = |set: &'static str| all.iter().filter(move |c| c.split == split && c.set == set);
    let (mut english, mut loads) = (0, 0);
    for c in of("indian_english").chain(of("real_word")).chain(of("synthetic").filter(|c| !["karo", "kholo", "badhao", "ruko"].iter().any(|w| c.text.contains(w)))) {
        let ev = rig.play(&load(&c.file)?, None, false).1;
        english += 1;
        // Loading shows within this time, even when nobody waits for its end.
        std::thread::sleep(Duration::from_millis(100));
        if memory()[1] > base + 100.0 {
            loads += 1;
            println!("loaded for {} | {} | {}", c.file, c.text, ev.iter().filter_map(|(_, e)| match e { VoiceEvent::Final { text, confidence, .. } => Some(format!("{confidence:.2} {text}")), _ => None }).collect::<Vec<_>>().join(" -> "));
            for on in [false, true] { rig.engine.configure(config(on)); }
            std::thread::sleep(Duration::from_secs(5));
        }
    }
    let mut out = json!({ "english_clips": english, "english_clips_that_loaded_it": loads });
    for warm in [false, true] {
        let (mut asked, mut answered, mut after) = (0, 0, vec![]);
        for c in of("hinglish").step_by(2).take(12) {
            if !warm { for on in [false, true] { rig.engine.configure(config(on)); } std::thread::sleep(Duration::from_secs(1)); }
            let ev = rig.play(&load(&c.file)?, None, true).1;
            let finals: Vec<_> = ev.iter().filter_map(|(_, e)| match e { VoiceEvent::Final { utterance, confidence, secondary, since_speech_end_ms, .. } => Some((*utterance, *confidence, *secondary, f64::from(*since_speech_end_ms))), _ => None }).collect();
            for f in finals.iter().filter(|f| f.2) {
                asked += 1; after.push(f.3);
                // When the model was too late the first answer comes back unchanged.
                answered += !finals.iter().any(|g| !g.2 && (g.0, g.1) == (f.0, f.1)) as usize;
            }
        }
        out[if warm { "hinglish_loaded" } else { "hinglish_not_loaded" }] = json!({ "asked": asked, "answered_in_time": answered, "answer_after_speech_end": summarize("ms", after) });
    }
    out["other_programs_cpu_percent"] = json!(other_load());
    println!("{out}");
    let mut all = results();
    all["second_model"][split] = out;
    write(&all)
}

/// Sound far below normal speech, which nobody means for Skyjet: what does it set off, per minute? `level` is the loudness
/// of the whole clip in dBFS. Idle for commands and loads of the second model, then with a task running for interruptions.
fn faint(split: &str, label: &str, levels: &[String]) -> Result<()> {
    let rig = Rig::new()?;
    priority(true);
    let base = memory()[1];
    let config = |on| VoiceConfig { model_dir: root().join("models").to_string_lossy().into_owned(), secondary_enabled: on, ..Default::default() };
    let all: Vec<Clip> = clips()?.into_iter().filter(|c| c.split == split).collect();
    let mut sounds: Vec<(&str, Vec<f32>)> = pink(16000 * 40).chunks(16000 * 5).map(|x| ("room_noise", x.to_vec())).collect();
    for c in all.iter().filter(|c| ["fan", "typing"].contains(&c.label.as_str())) { sounds.push((if c.label == "fan" { "fan" } else { "typing" }, load(&c.file)?)) }
    for c in all.iter().filter(|c| c.set == "indian_english").step_by(2) { sounds.push(("distant_talk", reverb(&low_pass(&load(&c.file)?, 3000.0)))) }
    let mut file = results();
    let out = &mut file["faint_sound_per_minute"][label][split];
    for level in levels {
        let level: f32 = level.parse()?;
        for kind in ["room_noise", "fan", "typing", "distant_talk"] {
            if !chosen(kind) { continue }
            let (mut minutes, mut n) = (0.0, [0usize; 6]);
            for (_, x) in sounds.iter().filter(|s| s.0 == kind) {
                let y = gain(x, level - 20.0 * rms(x).max(1e-6).log10());
                minutes += (y.len() + 48000) as f64 / 960e3;
                rig.engine.set_busy(false);
                let ev = rig.play(&y, None, false).1;
                n[0] += ev.iter().filter(|(_, e)| matches!(e, VoiceEvent::SpeechStart { .. })).count();
                n[1] += ev.iter().filter(|(_, e)| matches!(e, VoiceEvent::Final { secondary: false, .. })).count();
                n[5] += ev.iter().filter(|(_, e)| matches!(e, VoiceEvent::Partial { paused: true, .. })).count();
                std::thread::sleep(Duration::from_millis(150));
                if memory()[1] > base + 100.0 {
                    n[2] += 1;
                    for on in [false, true] { rig.engine.configure(config(on)); }
                    std::thread::sleep(Duration::from_secs(4));
                }
                rig.engine.set_busy(true);
                let ev = rig.play(&y, None, false).1;
                n[3] += ev.iter().filter(|(_, e)| matches!(e, VoiceEvent::SpeechStart { .. })).count();
                n[4] += ev.iter().filter(|(_, e)| matches!(e, VoiceEvent::Interruption { .. })).count();
            }
            let per = |i: usize| round(n[i] as f64 / minutes);
            let v = json!({ "minutes": round(minutes), "speech_starts": per(0), "finals": per(1), "paused_partials": per(5), "second_model_loads": per(2), "task_held": per(3), "task_interrupted": per(4), "counts": n });
            println!("{level} dBFS {kind}: {v}");
            out[format!("{level} dBFS {kind}")] = v;
        }
    }
    out["_conditions"] = json!({ "power": power(), "other_programs_cpu_percent": other_load() });
    write(&file)
}

/// What the engine holds in memory at each stage, resident and private, in MB. `peak` is the highest while speaking.
fn engine_memory() -> Result<()> {
    let say = |what: &str| println!("{what:<44} {:?}", memory());
    say("nothing loaded");
    let rig = Rig::new()?;
    priority(false);
    std::thread::sleep(Duration::from_secs(3));
    say("ready, idle");
    let all = clips()?;
    let of = |set: &'static str| all.iter().filter(move |c| c.set == set && c.split == "tune");
    let watch = |clips: Vec<&Clip>| -> Result<[f64; 2]> {
        let (stop, seen) = (Arc::new(std::sync::atomic::AtomicBool::new(false)), Arc::new(Mutex::new([0.0f64; 2])));
        let (s, m) = (stop.clone(), seen.clone());
        let t = std::thread::spawn(move || while !s.load(std::sync::atomic::Ordering::Relaxed) { let n = memory(); let mut p = m.lock().unwrap(); *p = [p[0].max(n[0]), p[1].max(n[1])]; drop(p); std::thread::sleep(Duration::from_millis(20)); });
        for c in clips {
            let (start, ev) = rig.play(&load(&c.file)?, None, true);
            for (t, e) in ev { if let VoiceEvent::Final { text, confidence, secondary, since_speech_end_ms, .. } = e { println!("  {:.1} s: secondary={secondary} {confidence:.2} {since_speech_end_ms:.0} ms after speech: {text}", (t - start).as_secs_f64()) } }
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        t.join().unwrap();
        let p = *seen.lock().unwrap();
        Ok(p)
    };
    println!("peak while speaking English {:?}", watch(of("indian_english").step_by(5).take(3).collect())?);
    say("idle after English");
    println!("peak while speaking Hinglish {:?}", watch(of("hinglish").step_by(4).take(4).collect())?);
    say("idle after Hinglish, second model kept");
    if std::env::var_os("WAIT").is_some() { std::thread::sleep(Duration::from_secs(302)); say("five minutes later") }
    rig.engine.configure(VoiceConfig { model_dir: root().join("models").to_string_lossy().into_owned(), secondary_enabled: false, ..Default::default() });
    std::thread::sleep(Duration::from_secs(2));
    say("second model off");
    Ok(())
}

/// Prints everything the engine says about some clips.
fn say(files: &[String]) -> Result<()> {
    let rig = Rig::new()?;
    if let Ok(v) = std::env::var("VOICE") {
        let m = Speaker::load(&root().join("models/speaker.onnx"))?;
        rig.engine.set_speaker(average(&load(&v)?.chunks(24_000).filter_map(|x| m.embed(x)).collect::<Vec<_>>(), -1.0));
    }
    for f in files {
        let x = load(f)?;
        let (start, ev) = rig.play(&x, None, true);
        println!("{f}: onset {:.2} s, length {:.2} s", speech_onset(&x), x.len() as f64 / 16e3);
        for (t, e) in ev { println!("  {:.2} {}", t.saturating_duration_since(start).as_secs_f64(), serde_json::to_string(&e)?) }
    }
    Ok(())
}

fn power() -> Value {
    let mut s = windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
    unsafe { windows::Win32::System::Power::GetSystemPowerStatus(&mut s) }.ok();
    json!({ "plugged_in": s.ACLineStatus == 1, "battery_percent": s.BatteryLifePercent })
}
fn priority(low: bool) {
    use windows::Win32::System::Threading::*;
    unsafe { SetPriorityClass(GetCurrentProcess(), if low { BELOW_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS }) }.ok();
}

fn eval(split: &str, label: &str, only: &str) -> Result<()> {
    let all: Vec<Clip> = clips()?.into_iter().filter(|c| c.split == split).collect();
    anyhow::ensure!(!all.is_empty(), "the split is `tune` or `held`");
    priority(true);
    let t = Instant::now();
    let rig = Rig::new()?;
    println!("{label} {split}: ready after {:.1} s, {}", t.elapsed().as_secs_f64(), power());
    for (name, run) in [("latency", &(|| latency(&rig, &all, std::env::var("ROUNDS").map_or(3, |v| v.parse().unwrap()))) as &dyn Fn() -> Result<Value>), ("stops", &|| stops(&rig, &all)), ("rejection", &|| rejection(&rig, &all)), ("video_simulated_echo", &|| video(&rig, &all)), ("flow", &|| flow(&rig, &all)), ("cutoff", &|| cutoff(&rig, &all)), ("quality", &|| quality(&rig, &all))] {
        if !name.contains(only) { continue }
        println!("{name}");
        priority(!["latency", "stops", "flow", "video_simulated_echo"].contains(&name));
        let (a, wall) = (cpu(), Instant::now());
        let mut v = run()?;
        let b = cpu();
        v["_conditions"] = json!({ "power": power(), "other_programs_cpu_percent": (((b[0] - a[0]) - (b[2] - a[2])) / (b[1] - a[1]) * 100.0).round(), "own_cpu_cores": round((b[2] - a[2]) / wall.elapsed().as_secs_f64()), "peak_ram_mb": peak_mb().round() });
        println!("  {}", v["_conditions"]);
        let mut all = results();
        all["eval"][label][split][name] = v;
        write(&all)?;
    }
    Ok(())
}

/// Decode time by thread count, and how long the detector and the second model take.
fn decode() -> Result<()> {
    let m = root().join("models");
    let x = clips()?.into_iter().filter(|c| c.set == "indian_english" && c.split == "tune").take(3).map(|c| load(&c.file)).collect::<Result<Vec<_>>>()?.concat();
    println!("{}", power());
    for threads in [2, 3, 4] {
        for beam in [false, true] {
            let o = Offline::load(&m.join("speech"), threads, "", beam)?;
            let hot = if beam { o.hotwords(&VOCABULARY.iter().map(|s| s.to_string()).collect::<Vec<_>>()) } else { String::new() };
            o.decode(&x[..16000], &hot);
            let row: Vec<String> = [0.3, 0.5, 1.0, 2.0, 3.0].iter().map(|s| { let v = summarize("", (0..12).map(|i| { let t = Instant::now(); o.decode(&x[i * 1600..][..(s * 16e3) as usize], &hot); std::thread::sleep(Duration::from_millis(40)); t.elapsed().as_secs_f64() * 1e3 - 40.0 })); format!("{s}s {:.0}/{:.0}", v.p50_ms, v.p95_ms) }).collect();
            println!("{threads} threads beam={beam}: {}", row.join("  "));
        }
    }
    Ok(())
}

/// Enrols each Indian-English speaker on three clips and scores everyone's other clips.
/// Profiles of 12 s of English; tried on other sentences of the same voice, also in noise and in Hindi, and on everybody else.
/// HINDI_AUDIO adds the clips of hindi.py: synthetic Hindi and Hinglish voices, and real FLEURS speakers as strangers.
fn speakers(model: &Path) -> Result<Value> {
    let m = Speaker::load(model)?;
    let mut by: BTreeMap<String, Vec<(&str, Vec<f32>)>> = BTreeMap::new();
    for c in clips()?.into_iter().filter(|c| ["indian_english", "synthetic"].contains(&c.set.as_str())) { by.entry(c.speaker.clone()).or_default().push(("english", load(&c.file)?)) }
    for v in by.values_mut() { v.sort_by_key(|x| std::cmp::Reverse(x.1.len())) }
    if let Some(dir) = std::env::var_os("HINDI_AUDIO").map(PathBuf::from) {
        for voice in ["Heera", "Ravi"] { for i in 0..40 { by.entry(voice.into()).or_default().push(("hindi", read_wav(&dir.join(format!("hinglish_heldout_{voice}_{i}.wav")))?)) } }
        let mut real: Vec<_> = std::fs::read_dir(dir.join("fleurs"))?.flatten().map(|e| e.path()).collect();
        real.sort();
        for f in real.iter().step_by((real.len() / 60).max(1)) { by.entry(format!("fleurs {}", f.display())).or_default().push(("hindi", read_wav(f)?)) }
    }
    // Synthetic voices of one maker are easier to tell apart than people, so they are counted separately.
    let kind = |who: &str| if who.starts_with(|c: char| c.is_uppercase()) { "synthetic" } else { "real" };
    let (mut own, mut other, mut cost) = (BTreeMap::<String, Vec<f32>>::new(), BTreeMap::<String, Vec<f32>>::new(), vec![]);
    let mut profiles = vec![];
    for (who, mine) in by.iter().filter(|b| !b.0.starts_with("fleurs")) {
        let (mut profile, mut used) = (vec![], 0);
        while profile.len() < 12 * 16000 && mine[used].0 == "english" { profile.extend_from_slice(&mine[used].1); used += 1 }
        profiles.push((who, used, m.embed(&profile).context("no embedding")?));
    }
    for (whose, theirs) in &by {
        for (i, (lang, x)) in theirs.iter().enumerate() {
            let from = (speech_onset(x) * 16e3) as usize;
            // The engine does not refuse a turn with less voice than this.
            let long = x.iter().rev().skip_while(|v| v.abs() < 0.02).count().saturating_sub(from) >= 12_800;
            for (sound, x) in [("clean", x), ("noise 10 dB", &mix(x, &pink(x.len()), 10.0))] {
                for (length, n) in [("1.0 s", 16000), ("3.0 s", 48000)] {
                    let t = Instant::now();
                    let Some(e) = m.embed(&x[from.min(x.len())..(from + n).min(x.len())]) else { continue };
                    cost.push(t.elapsed().as_secs_f64() * 1e3);
                    for (who, used, me) in &profiles {
                        if *who != whose { other.entry(format!("{} {length}", kind(whose))).or_default().push(similarity(me, &e)) }
                        else if i >= *used { own.entry(format!("{} {lang} {sound} {}", kind(who), if long { length } else { "short" })).or_default().push(similarity(me, &e)) }
                    }
                }
            }
        }
    }
    let limits = [0.10f32, 0.15, 0.20, 0.25, 0.30, 0.35, 0.40, 0.45];
    let below = |all: &BTreeMap<String, Vec<f32>>| all.iter().map(|(k, s)| (k.clone(), json!({ "n": s.len(), "refused_at": limits.iter().map(|t| (format!("{t:.2}"), s.iter().filter(|s| *s < t).count())).collect::<BTreeMap<_, _>>() }))).collect::<BTreeMap<_, _>>();
    let out = json!({ "model": model.file_name().unwrap().to_string_lossy(), "embed": summarize("ms", cost), "owner": below(&own), "stranger": below(&other) });
    println!("{}", serde_json::to_string(&out)?);
    Ok(out)
}

fn write(v: &Value) -> Result<()> { Ok(std::fs::write(root().join("bench/voice/results.json"), serde_json::to_string_pretty(v)?)?) }
fn save(section: &str, v: Value) -> Result<()> {
    let mut all = results();
    all[section] = v;
    write(&all)
}

fn main() -> Result<()> {
    std::sync::LazyLock::force(&START);
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("asr") => asr(a.get(1).map_or("3", String::as_str), a.get(2).map_or("", String::as_str)),
        Some("eval") => eval(a.get(1).map_or("tune", String::as_str), a.get(2).map_or("current", String::as_str), a.get(3).map_or("", String::as_str)),
        Some("decode") => decode(),
        Some("faint") => faint(a.get(1).map_or("tune", String::as_str), a.get(2).map_or("current", String::as_str), &a[3..]),
        Some("memory") => engine_memory(),
        Some("second") => second(a.get(1).map_or("tune", String::as_str)),
        Some("say") => say(&a[1..]),
        Some("speakers") => save("voice_profile", speakers(&root().join("models/speaker.onnx"))?),
        Some("one") => { println!("{}", one(a[1].as_ref(), &a[2], &a[3], a[4].parse()?, a.len() > 5)?); Ok(()) }
        _ => anyhow::bail!("usage: bench_voice eval <tune|held> <label> [latency|stops|flow|rejection|video|cutoff|quality] | say <clip>... | memory | second <tune|held> | faint <tune|held> <label> <dBFS>... | decode | asr [every-nth-clip] [name] | speakers"),
    }
}
