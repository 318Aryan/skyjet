//! Compares recognisers on this machine. Each model runs in its own child process so its memory is its own.
//!   bench_voice asr <every-nth-clip> [name] all candidates found in models/_dl -> bench/voice/results.json
//!   bench_voice pipeline [nth] | barge | video | speakers | second | hinglish | denoise   the whole engine, interruptions, speaker check
//!   bench_voice early <dir>                how soon re-decoding names the first word
//!   bench_voice one <dir> <mode> <lang> <n> one candidate, JSON on stdout
//! Latency is computed on a virtual real-time clock: audio "arrives" at 1x and each block waits for the previous decode.
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use skyfall_core::{VoiceConfig, VoiceEvent, metrics::summarize};
use skyfall_voice::{UNCERTAIN, VoiceEngine, asr::*};
use std::{cell::Cell, collections::BTreeMap, path::{Path, PathBuf}, sync::{Arc, Mutex, OnceLock, Weak, mpsc::{Receiver, channel}}, time::{Duration, Instant}};

#[derive(Deserialize, Clone)]
struct Clip { file: String, set: String, kind: String, #[serde(default)] text: String, #[serde(default)] label: String, #[serde(default)] speaker: String }

fn root() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("../..") }

fn clips() -> Result<Vec<Clip>> {
    let mut all = Vec::new();
    for m in ["manifest_real.json", "manifest_synthetic.json"] {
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
    for c in clips()?.into_iter().filter(|c| c.set != "noise_real") {
        let k = seen.entry(c.set.clone()).or_default(); *k += 1;
        if !(*k - 1).is_multiple_of(nth) { continue }
        let x = load(&c.file)?;
        if c.set == "arctic_indian_english" {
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

/// How soon can an offline model name the first word of a clip that is still being spoken, and what does each try cost?
fn early(dir: &Path) -> Result<()> {
    let m = Offline::load(dir, 4, "", false)?;
    m.decode(&vec![0.0; 16000], "");
    let mut cost: BTreeMap<usize, Vec<f64>> = BTreeMap::new();
    for c in clips()?.into_iter().filter(|c| words(&c.text).len() < 3 || c.set == "arctic_indian_english").step_by(3) {
        let Ok(x) = load(&c.file) else { continue };
        let on = (speech_onset(&x) * 16e3) as usize;
        let from = on.saturating_sub(3200);
        let mut line = String::new();
        for t in (200..=1000).step_by(100) {
            let to = (on + t * 16).min(x.len());
            let now = Instant::now();
            let h = m.decode(&x[from..to], "");
            cost.entry(t).or_default().push(now.elapsed().as_secs_f64() * 1e3);
            line += &format!(" {t}:{}({:.2})", h.text, h.confidence);
        }
        println!("{} |{line}", c.text);
    }
    for (t, v) in cost { println!("{t} ms of speech: {:?}", summarize("decode", v)) }
    Ok(())
}

/// Clips the first model is unsure of: does the second opinion help, and how long does it take?
fn second() -> Result<()> {
    let m = root().join("models");
    let (a, b) = (Offline::load(&m.join("speech"), 4, "", true)?, Streaming::load(&m.join("hinglish"), 4)?);
    let (mut ms, mut n, mut sets) = (vec![], 0, BTreeMap::<String, [usize; 7]>::new());
    for c in clips()?.into_iter().filter(|c| c.kind != "nonspeech") {
        let x = load(&c.file)?;
        let h = a.decode(&x, "");
        let (want, first) = (words(&c.text), words(&h.text));
        let s = sets.entry(c.set.clone()).or_default();
        s[0] += 1;
        if h.confidence >= UNCERTAIN { s[1] += (errors(&want, &first) > 0) as usize; continue }
        n += 1;
        let t = Instant::now();
        let mut st = b.stream("", Some("auto"));
        st.accept(&x);
        let g = st.finish();
        ms.push(t.elapsed().as_secs_f64() * 1e3);
        eprintln!("{:.2} {} | {} | {:.2} {}", h.confidence, c.text, h.text, g.confidence, g.text);
        let second = words(&g.text);
        s[2] += 1; s[3] += want.len(); s[4] += errors(&want, &first); s[5] += errors(&want, &second); s[6] += second.is_empty() as usize;
    }
    let out = json!({ "threshold": UNCERTAIN, "asked": n, "decode": summarize("ms", ms), "sets": sets.iter().map(|(k, s)| (k.clone(), json!({ "clips": s[0], "confident_but_wrong": s[1],
        "asked": s[2], "words": s[3], "errors_first": s[4], "errors_second": s[5], "second_empty": s[6] }))).collect::<serde_json::Map<_, _>>() });
    println!("{out}");
    save("second_opinion", out)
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
/// One engine over the real pipeline, with every event time-stamped.
/// `complete` stands in for the runtime: once a partial equals it, the engine is told that the command is complete.
struct Rig { engine: Arc<VoiceEngine>, complete: Arc<Mutex<String>>, events: Receiver<(Instant, VoiceEvent)>, fed: Cell<usize>, levels: Cell<usize> }
impl Rig {
    fn new(secondary: bool) -> Result<Self> {
        let (tx, events) = channel();
        let model_dir = root().join("models").to_string_lossy().into_owned();
        let complete = Arc::new(Mutex::new(String::from("-")));
        let (me, want) = (Arc::new(OnceLock::<Weak<VoiceEngine>>::new()), complete.clone());
        let handle = me.clone();
        let engine = Arc::new(VoiceEngine::start(VoiceConfig { model_dir, secondary_enabled: secondary, ..Default::default() }, move |e| {
            if let (VoiceEvent::Partial { text, .. }, Some(v)) = (&e, handle.get().and_then(Weak::upgrade)) && words(text).concat() == *want.lock().unwrap() { v.set_endpoint_hint(true) }
            let _ = tx.send((Instant::now(), e));
        })?);
        let _ = me.set(Arc::downgrade(&engine));
        loop {
            match events.recv_timeout(Duration::from_secs(120))?.1 { VoiceEvent::Ready => break, VoiceEvent::Error { message } => anyhow::bail!(message), _ => {} }
        }
        Ok(Self { engine, complete, events, fed: 0.into(), levels: 0.into() })
    }
    /// Plays a clip between silences and returns all events after the levels are dropped, with the start time.
    fn play(&self, x: &[f32], speakers: Option<&[f32]>, realtime: bool) -> (Instant, Vec<(Instant, VoiceEvent)>) {
        let room = |n: usize| pink(n).into_iter().map(|v| v * 0.002).collect::<Vec<_>>();
        let start = Instant::now();
        self.engine.feed(&room(8000), None, realtime);
        self.engine.feed(x, speakers, realtime);
        self.engine.feed(&room(27200), None, realtime);
        self.engine.feed(&vec![0.0; 32000], None, false);
        // Every 512 samples yield one level, so counting them tells when the pipeline has caught up.
        self.fed.set(self.fed.get() + 8000 + x.len() + 27200 + 32000);
        let mut out = Vec::new();
        while self.levels.get() + 10 < self.fed.get() / 512 {
            match self.events.recv_timeout(Duration::from_secs(20)).expect("the pipeline stopped") {
                (_, VoiceEvent::Level { .. }) => self.levels.set(self.levels.get() + 1),
                e => out.push(e),
            }
        }
        (start + Duration::from_millis(500), out)
    }
}

fn pipeline(nth: usize) -> Result<()> {
    let rig = Rig::new(false)?;
    let (mut out, mut all) = (json!({}), clips()?);
    all.retain(|c| c.kind != "nonspeech");
    for (set, step, hint) in [("synthetic_commands", nth, false), ("synthetic_commands", nth, true), ("arctic_indian_english", nth * 2, false)] {
        let (mut first, mut last, mut score, mut lost) = (vec![], vec![], Score::default(), 0);
        for c in all.iter().filter(|c| c.set == set).step_by(step) {
            let x = load(&c.file)?;
            let want = words(&c.text);
            *rig.complete.lock().unwrap() = if hint { want.concat() } else { "-".into() };
            let (start, ev) = rig.play(&x, None, true);
            let on = start + Duration::from_secs_f64(speech_onset(&x));
            if let Some((t, _)) = ev.iter().find(|(_, e)| matches!(e, VoiceEvent::Partial { .. })) { first.push((*t - on).as_secs_f64() * 1e3) }
            let text: Vec<String> = ev.iter().filter_map(|(_, e)| match e { VoiceEvent::Final { text, since_speech_end_ms, .. } => { last.push(f64::from(*since_speech_end_ms)); Some(text.clone()) } _ => None }).collect();
            lost += text.is_empty() as usize;
            let got = words(&text.join(" "));
            let e = errors(&want, &got);
            if e > 0 { eprintln!("{} -> {:?}", c.text, text) }
            score.clips += 1; score.words += want.len(); score.errors += e; score.exact += (want.concat() == got.concat()) as usize;
        }
        let set = format!("{set}{}", if hint { "_with_complete_hint" } else { "" });
        out[&set] = json!({ "clips": score.clips, "wer": score.errors as f64 / score.words as f64, "exact": score.exact as f64 / score.clips as f64, "no_final": lost,
            "first_partial_after_onset": summarize("ms", first), "final_after_speech_end": summarize("ms", last) });
        println!("{set}: {}", out[&set]);
    }
    out["peak_ram_mb"] = json!(peak_mb());
    save("pipeline_realtime", out)
}

/// Real Hinglish and real noise through the engine with the second model on: RAM, delay, and what is lost or invented.
fn hinglish() -> Result<()> {
    let rig = Rig::new(true)?;
    let (mut n, mut finals, mut late, mut lost, mut invented, mut noise) = (0, 0, vec![], 0, 0, 0);
    for c in clips()?.into_iter().filter(|c| c.set == "slr104_hinglish" || c.kind == "nonspeech").step_by(2) {
        let ev = rig.play(&load(&c.file)?, None, c.kind != "nonspeech").1;
        std::thread::sleep(Duration::from_millis(if c.kind == "nonspeech" { 0 } else { 2500 }));
        let ev: Vec<VoiceEvent> = ev.into_iter().map(|e| e.1).chain(rig.events.try_iter().filter_map(|(_, e)| if matches!(e, VoiceEvent::Level { .. }) { rig.levels.set(rig.levels.get() + 1); None } else { Some(e) })).collect();
        let said: Vec<_> = ev.iter().filter_map(|e| match e { VoiceEvent::Final { text, since_speech_end_ms, secondary, .. } => { if *secondary { late.push(f64::from(*since_speech_end_ms)) } Some(text.clone()) } _ => None }).collect();
        if c.kind == "nonspeech" { noise += 1; invented += !said.is_empty() as usize; if !said.is_empty() { eprintln!("{} -> {said:?}", c.label) } continue }
        n += 1; finals += said.len(); lost += said.is_empty() as usize;
        eprintln!("{} -> {said:?}", c.text);
    }
    let out = json!({ "clips": n, "finals": finals, "clips_without_final": lost, "second_final_after_speech_end": summarize("ms", late), "nonspeech_clips": noise, "nonspeech_finals": invented, "peak_ram_mb_both_models": peak_mb() });
    println!("{out}");
    save("hinglish_pipeline", out)
}

/// Does GTCRN noise suppression help recognition, or keep the voice detector shut on noise?
fn denoise() -> Result<()> {
    use sherpa_onnx::*;
    let cfg = OnlineSpeechDenoiserConfig { model: OfflineSpeechDenoiserModelConfig { gtcrn: OfflineSpeechDenoiserGtcrnModelConfig { model: Some(root().join("models/_dl/gtcrn/gtcrn_simple.onnx").to_string_lossy().into_owned()) }, num_threads: 1, ..Default::default() } };
    let gtcrn = OnlineSpeechDenoiser::create(&cfg).context("no gtcrn model")?;
    let clean = |x: &[f32]| { gtcrn.reset(); let mut y = gtcrn.run(x, RATE).samples; y.extend(gtcrn.flush().samples); y };
    let vad = VoiceActivityDetector::create(&VadModelConfig { silero_vad: SileroVadModelConfig { model: Some(root().join("models/silero_vad.onnx").to_string_lossy().into_owned()), threshold: 0.5, min_silence_duration: 0.1, min_speech_duration: 0.05, window_size: 512, max_speech_duration: 60.0 }, sample_rate: RATE, num_threads: 1, ..Default::default() }, 65.0).context("no vad")?;
    let opens = |x: &[f32]| { vad.reset(); x.chunks_exact(512).any(|f| { vad.accept_waveform(f); vad.detected() }) };
    let asr = Offline::load(&root().join("models/speech"), 4, "", true)?;
    let (mut table, mut vads, mut cost) = (BTreeMap::<String, [usize; 3]>::new(), [0usize; 3], (0.0, 0.0));
    for c in clips()?.into_iter().filter(|c| c.set == "arctic_indian_english").step_by(2) {
        let x = load(&c.file)?;
        for (name, x) in [("clean".to_owned(), x.clone()), ("pink_10dB".into(), mix(&x, &pink(x.len()), 10.0)), ("pink_5dB".into(), mix(&x, &pink(x.len()), 5.0))] {
            let want = words(&c.text);
            let t = Instant::now();
            let y = clean(&x);
            cost.0 += t.elapsed().as_secs_f64(); cost.1 += x.len() as f64 / 16e3;
            let e = table.entry(name).or_default();
            e[0] += want.len(); e[1] += errors(&want, &words(&asr.decode(&x, "").text)); e[2] += errors(&want, &words(&asr.decode(&y, "").text));
        }
    }
    for c in clips()?.into_iter().filter(|c| c.kind == "nonspeech") { let x = load(&c.file)?; vads[0] += 1; vads[1] += opens(&x) as usize; vads[2] += opens(&clean(&x)) as usize; }
    let out = json!({ "rtf": cost.0 / cost.1, "wer": table.iter().map(|(k, e)| (k.clone(), json!({ "raw": e[1] as f64 / e[0] as f64, "gtcrn": e[2] as f64 / e[0] as f64 }))).collect::<serde_json::Map<_, _>>(),
        "vad_opens_on_nonspeech": { "clips": vads[0], "raw": vads[1], "gtcrn": vads[2] } });
    println!("{out}");
    save("noise_suppression", out)
}

/// A tune over a beat: generated, no recording involved.
fn music(n: usize) -> Vec<f32> {
    (0..n).map(|i| {
        let t = i as f32 / 16e3;
        let f = [261.6, 329.6, 392.0, 523.3][(t * 4.0) as usize % 4];
        let (note, beat) = ((-(t * 4.0).fract() * 3.0).exp(), (-(t * 2.0).fract() * 20.0).exp());
        0.1 * note * (1..5).map(|h| (std::f32::consts::TAU * f * h as f32 * t).sin() / h as f32).sum::<f32>() + 0.2 * beat * (std::f32::consts::TAU * 60.0 * t).sin()
    }).collect()
}

fn barge() -> Result<()> {
    let rig = Rig::new(false)?;
    rig.engine.set_busy(true);
    let all = clips()?;
    let mut out = json!({});
    let interrupted = |ev: &[(Instant, VoiceEvent)]| ev.iter().find(|(_, e)| matches!(e, VoiceEvent::Interruption { .. })).map(|e| e.0);
    for (name, want, nth) in [("stop_words", &["stop", "wait", "ruko", "cancel that"][..], 1), ("commands", &[][..], 4)] {
        let (mut ms, mut missed, mut n) = (vec![], vec![], 0);
        for c in all.iter().filter(|c| c.set == "synthetic_commands" && if want.is_empty() { words(&c.text).len() > 1 && c.text != "cancel that" } else { want.contains(&c.text.as_str()) }).step_by(nth) {
            let x = load(&c.file)?;
            let (start, ev) = rig.play(&x, None, true);
            n += 1;
            match interrupted(&ev) { Some(t) => ms.push((t - start).as_secs_f64() * 1e3 - speech_onset(&x) * 1e3), None => missed.push(format!("{} {:?}", c.file, ev.last().map(|e| &e.1))) }
        }
        out[name] = json!({ "clips": n, "missed": missed, "after_onset": summarize("ms", ms) });
        println!("{name}: {}", out[name]);
    }
    let mut noise: Vec<(String, Vec<f32>)> = all.iter().filter(|c| c.kind == "nonspeech").map(|c| Ok((c.label.clone(), load(&c.file)?))).collect::<Result<_>>()?;
    noise.push(("generated_fan".into(), pink(16000 * 20).into_iter().map(|v| v * 0.3).collect()));
    noise.push(("generated_music".into(), music(16000 * 20)));
    let (mut by, mut seconds) = (BTreeMap::<String, [usize; 4]>::new(), 0.0);
    for (label, x) in noise {
        seconds += x.len() as f64 / 16e3;
        let s = by.entry(label.clone()).or_default();
        s[0] += 1;
        rig.engine.set_busy(true);
        let ev = rig.play(&x, None, false).1;
        s[1] += ev.iter().any(|e| matches!(e.1, VoiceEvent::SpeechStart { .. })) as usize;
        s[2] += interrupted(&ev).is_some() as usize;
        rig.engine.set_busy(false);
        let ev = rig.play(&x, None, false).1;
        s[3] += ev.iter().any(|e| matches!(e.1, VoiceEvent::Final { .. })) as usize;
        for e in ev { if let VoiceEvent::Final { text, confidence, .. } = e.1 { eprintln!("noise {label} -> {confidence:.2} {text}") } }
    }
    let sum = |i: usize| by.values().map(|v| v[i]).sum::<usize>();
    out["nonspeech"] = json!({ "clips": sum(0), "seconds": seconds, "vad_opened": sum(1), "false_interruptions": sum(2), "false_finals_when_idle": sum(3),
        "by_label": by.iter().map(|(k, v)| (k.clone(), json!({ "clips": v[0], "vad_opened": v[1], "false_interruptions": v[2], "false_finals_when_idle": v[3] }))).collect::<BTreeMap<_, _>>() });
    println!("nonspeech: {}", out["nonspeech"]);

    save("barge_in", out)
}

/// A video plays on the speakers; the microphone hears it quieter, late and with a little room noise. Simulated echo path.
fn video() -> Result<()> {
    let rig = Rig::new(false)?;
    let all = clips()?;
    let interrupted = |ev: &[(Instant, VoiceEvent)]| ev.iter().any(|(_, e)| matches!(e, VoiceEvent::Interruption { .. }));
    rig.engine.set_busy(true);
    let user: Vec<Vec<f32>> = all.iter().filter(|c| ["stop", "open gmail", "close this window"].contains(&c.text.as_str())).map(|c| load(&c.file)).collect::<Result<_>>()?;
    let (mut n, mut leaked, mut over, mut heard) = (0, 0, 0, 0);
    for (i, c) in all.iter().filter(|c| c.set == "arctic_indian_english").step_by(5).enumerate() {
        let x = load(&c.file)?;
        let echo: Vec<f32> = (0..x.len()).map(|i| 0.3 * i.checked_sub(1280).map_or(0.0, |j| x[j]) + 0.1 * i.checked_sub(2100).map_or(0.0, |j| x[j])).zip(pink(x.len())).map(|(a, b)| a + b * 0.003).collect();
        n += 1;
        leaked += interrupted(&rig.play(&echo, Some(&x), true).1) as usize;
        let u = &user[i % user.len()];
        let both: Vec<f32> = echo.iter().enumerate().map(|(i, v)| v + i.checked_sub(9600).and_then(|j| u.get(j)).unwrap_or(&0.0)).collect();
        over += 1;
        heard += interrupted(&rig.play(&both, Some(&x), true).1) as usize;
    }
    let out = json!({ "clips": n, "false_interruptions": leaked, "user_talking_over_it": over, "user_heard": heard });
    println!("{out}");
    save("video_on_speakers_simulated", out)
}

/// Enrols each Indian-English speaker on three clips and scores everyone's other clips.
fn speakers(model: &Path) -> Result<Value> {
    use skyfall_voice::speaker::{Speaker, similarity};
    let m = Speaker::load(model)?;
    let mut by: BTreeMap<String, Vec<Vec<f32>>> = BTreeMap::new();
    for c in clips()?.into_iter().filter(|c| c.set == "arctic_indian_english") { by.entry(c.speaker.clone()).or_default().push(load(&c.file)?) }
    let mut out = json!({ "model": model.file_name().unwrap().to_string_lossy() });
    for (name, len) in [("full_clip", usize::MAX), ("first_1.0_s", 16000), ("first_0.6_s", 9600)] {
        let (mut same, mut other, mut cost) = (vec![], vec![], vec![]);
        for (who, mine) in &by {
            let me = m.embed(&mine[..3].concat()).context("no embedding")?;
            for (whose, theirs) in &by {
                for x in &theirs[3..] {
                    let from = (speech_onset(x) * 16e3) as usize;
                    let t = Instant::now();
                    let e = m.embed(&x[from..(from.saturating_add(len)).min(x.len())]).context("no embedding")?;
                    cost.push(t.elapsed().as_secs_f64() * 1e3);
                    if who == whose { same.push(similarity(&me, &e)) } else { other.push(similarity(&me, &e)) }
                }
            }
        }
        let at = |t: f32| json!({ "owner_refused": same.iter().filter(|s| **s < t).count() as f64 / same.len() as f64, "stranger_accepted": other.iter().filter(|s| **s >= t).count() as f64 / other.len() as f64 });
        out[name] = json!({ "own": same.len(), "strangers": other.len(), "embed": summarize("ms", cost),
            "thresholds": ([0.3f32, 0.35, 0.4, 0.45, 0.5, 0.55, 0.6, 0.7].iter().map(|t| (format!("{t:.2}"), at(*t))).collect::<BTreeMap<_, _>>()) });
    }
    println!("{}", serde_json::to_string(&out)?);
    Ok(out)
}

fn save(section: &str, v: Value) -> Result<()> {
    let p = root().join("bench/voice/results.json");
    let mut all = results();
    all["machine"] = json!("one laptop, CPU only");
    all["kinds"] = json!({ "arctic_indian_english": "real read speech, 5 Indian-English speakers (CMU ARCTIC)", "slr104_hinglish": "real Hindi-English lecture speech (OpenSLR 104)",
        "synthetic_commands": "SYNTHETIC Windows voices Heera/Ravi (en-IN) and Mark (en-US); not real-user accuracy" });
    all[section] = v;
    // Other agents were compiling on the same laptop, so every section says how busy they kept it.
    if section != "asr" { all["cpu_percent_used_by_other_programs"][section] = json!(other_load()); }
    Ok(std::fs::write(p, serde_json::to_string_pretty(&all)?)?)
}

fn main() -> Result<()> {
    std::sync::LazyLock::force(&START);
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("asr") => asr(a.get(1).map_or("3", String::as_str), a.get(2).map_or("", String::as_str)),
        Some("pipeline") => pipeline(a.get(1).map_or(Ok(3), |v| v.parse())?),
        Some("barge") => barge(),
        Some("hinglish") => hinglish(),
        Some("denoise") => denoise(),
        Some("second") => second(),
        Some("video") => video(),
        Some("speakers") => {
            let d = root().join("models/_dl/speaker");
            save("speaker_check", json!([speakers(&d.join("campplus.onnx"))?, speakers(&d.join("wespeaker_en_voxceleb_resnet34_LM.onnx"))?]))
        }
        Some("early") => early(a[1].as_ref()),
        Some("one") => { println!("{}", one(a[1].as_ref(), &a[2], &a[3], a[4].parse()?, a.len() > 5)?); Ok(()) }
        _ => anyhow::bail!("usage: bench_voice asr [every-nth-clip] [name] | pipeline [nth] | barge | video | speakers | second | hinglish | denoise"),
    }
}
