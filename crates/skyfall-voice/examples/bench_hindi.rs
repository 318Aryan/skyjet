//! Hindi and Hinglish: does the right command run? One model per process reads each clip from the start.
//!   bench_hindi <model folder> <language or -> [FLEURS sentences] [show]
//!   bench_hindi engine <models folder> [FLEURS sentences] [show]     the app's own engine, in real time
//!   bench_hindi cloud <models folder> [FLEURS sentences] [show]      the same with Gemini Live listening too. COSTS MONEY: needs
//!     GEMINI_KEY_FILE, prints an estimate first and stops at 0.50 dollars. CLOUD_URL points it at another server.
//! The audio is made by bench/voice/hindi.py; HINDI_AUDIO names another folder. `devanagari` and `hinglish` clips are SYNTHETIC voices speaking the commands of
//! crates/skyfall-brain/tests/speech_*.tsv; `fleurs` are real people reading sentences. Results go to bench/voice/results.json.
#[path = "../../skyfall-brain/tests/common/mod.rs"]
mod common;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use sherpa_onnx::{OfflineQwen3ASRModelConfig, OfflineRecognizer, OfflineRecognizerConfig};
use skyfall_core::{VoiceConfig, VoiceEvent, Wish, metrics::summarize};
use skyfall_voice::{UNCERTAIN, VoiceEngine, asr::*};
use std::{path::{Path, PathBuf}, sync::{Mutex, atomic::{AtomicUsize, Ordering::Relaxed}, mpsc::{Receiver, channel}}, time::{Duration, Instant}};

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().replace(['\'', '’', '\u{93c}', '\u{200c}', '\u{200d}'], "").replace("\u{95c}", "ड").replace("\u{95d}", "ढ")
        .split(|c: char| !(c.is_alphanumeric() || ('\u{900}'..='\u{963}').contains(&c))).filter(|w| !w.is_empty()).map(String::from).collect()
}
/// Consonants only, so that "band" equals "बंद" whichever script a model writes.
fn sound(word: &str) -> String {
    let latin: String = word.chars().map(|c| match c {
        'क' | 'ख' | 'q' | 'c' => 'k', 'ग' | 'घ' => 'g', 'च' | 'छ' => 'C', 'ज' | 'झ' | 'z' => 'j', 'ट' | 'ठ' | 'त' | 'थ' => 't', 'ड' | 'ढ' | 'द' | 'ध' => 'd', 'र' | 'ऋ' | 'ृ' => 'r',
        'ण' | 'न' | 'ङ' | 'ञ' | 'ं' | 'ँ' => 'n', 'प' => 'p', 'फ' => 'f', 'ब' | 'भ' => 'b', 'म' => 'm', 'ल' | 'ळ' => 'l', 'व' | 'w' => 'v', 'श' | 'ष' | 'स' => 's',
        'अ'..='औ' => 'a', c if c.is_ascii_alphanumeric() => c, _ => '-',
    }).collect::<String>().replace("kh", "k").replace("ph", "f").replace('x', "ks");
    let mut out = String::new();
    for (i, c) in latin.chars().enumerate() { if c != '-' && (i == 0 || !"aeiouyh".contains(c)) && !out.ends_with(c) { out.push(if "aeiouyh".contains(c) { 'a' } else { c }) } }
    out
}
/// Could an assistant that knows Hindi still tell what was wanted? Every word that carries meaning has to be there by sound,
/// alone or joined with its neighbour. Politeness and grammar do not count.
fn recoverable(said: &str, heard: &str) -> bool {
    const LIGHT: &[&str] = &["na", "ko", "pe", "par", "ka", "ki", "ke", "se", "zara", "bhai", "yaar", "please", "ji", "dijiye", "do", "kar", "karo", "kardo", "de", "dena", "dijiyega", "mera", "meri", "ek", "hai", "ye", "yeh", "is", "isko", "wala", "wali", "thoda", "thodi", "thora", "arre", "aur",
        "ना", "को", "पे", "पर", "का", "की", "के", "से", "जरा", "भाई", "यार", "प्लीज", "जी", "दीजिए", "दो", "कर", "करो", "दे", "देना", "मेरा", "मेरी", "एक", "है", "ये", "यह", "इस", "इसको", "वाला", "वाली", "थोडा", "थोडी", "और"];
    let h: Vec<String> = words(heard).iter().map(|w| sound(w)).collect();
    let pairs = h.windows(2).map(|p| p.concat());
    let there: Vec<String> = h.iter().cloned().chain(pairs).collect();
    let mut key: Vec<String> = words(said).into_iter().filter(|w| !LIGHT.contains(&w.as_str())).collect();
    if key.is_empty() { key = words(said) }
    key.iter().map(|w| sound(w)).all(|k| there.iter().any(|t| k == *t || k.len() > 2 && strsim::normalized_levenshtein(&k, t) >= 0.66))
}

/// Qwen3-ASR through sherpa-onnx; the app does not use it.
fn qwen(dir: &Path) -> Result<OfflineRecognizer> {
    let p = |f: &str| Some(dir.join(f).to_string_lossy().into_owned());
    let mut cfg = OfflineRecognizerConfig::default();
    cfg.model_config.qwen3_asr = OfflineQwen3ASRModelConfig { conv_frontend: p("conv_frontend.onnx"), encoder: p("encoder.int8.onnx"), decoder: p("decoder.int8.onnx"), tokenizer: p("tokenizer"), hotwords: std::env::var("HOTWORDS").ok(), ..Default::default() };
    cfg.model_config.tokens = Some(String::new());
    cfg.model_config.num_threads = 4;
    OfflineRecognizer::create(&cfg).context("could not load Qwen3-ASR")
}
fn peak_mb() -> f64 {
    use windows::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
    let mut c = PROCESS_MEMORY_COUNTERS::default();
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32) }.ok().ok();
    c.PeakWorkingSetSize as f64 / 1048576.0
}
enum Model { Live(Streaming), Whole(Offline), Qwen(OfflineRecognizer), Engine(VoiceEngine, Receiver<VoiceEvent>) }

/// With `BUSY=1` a task is running and speech has to interrupt it.
static INTERRUPTED: AtomicUsize = AtomicUsize::new(0);
/// Everything the engine told about one clip, for the replay in app/src/runtime_tests.rs.
static EVENTS: Mutex<Vec<Value>> = Mutex::new(vec![]);
/// What Gemini wanted for one clip: all quick actions, or a request for the assistant, and how long after the voice.
type Wanted = Option<(Vec<Wish>, Option<String>, f32)>;
/// The words, how sure, and how long after the voice they came first.
type Said = (String, f32, f32);
/// Does it match a label of commands.tsv? As generous as the app: an app and its website are the same place.
fn fits(want: &str, w: &Wish) -> bool {
    let t = w.target.to_lowercase();
    let (kind, what) = want.split_once(':').unwrap_or((want, ""));
    let first = what.split(['.', '/', ' ', '?']).find(|p| !["mail", "www", "microsoft", "google", ""].contains(p)).unwrap_or(what);
    let named = || t.contains(first) || what.contains("mail.google") && t.contains("mail") || what.contains("chrome") && t.contains("chrome") || first == "visual" && t.contains("code");
    match (kind, w.action.as_str()) {
        ("app", "open_app" | "open_website" | "switch_to") | ("focus", "switch_to" | "open_app") | ("close", "close_app") | ("path", "open_folder") => named() || what == "fg",
        ("url", "web_search" | "open_website" | "open_app") if what.contains('?') => what.rsplit('=').next().unwrap().split('+').all(|p| t.contains(p)),
        ("url", "open_website" | "open_app") => named(),
        ("vol", a) => what == a.trim_start_matches("volume_") || what.strip_prefix("set:").is_some_and(|n| a == "volume_set" && t.contains(n)),
        ("media", a) => what == a || what == "stop" && a == "pause",
        ("scroll", a) => a == format!("scroll_{what}"),
        ("min", "minimize") | ("max", "maximize") | ("control", "stop") => kind != "control" || what == "stop",
        ("close", "close_tab") => what == "fg",
        ("key", a) => a == match what { "ctrl+t" => "new_tab", "ctrl+w" => "close_tab", "ctrl+tab" => "next_tab", "ctrl+shift+tab" => "previous_tab", "alt+left" => "back", "f5" => "refresh", "win+printscreen" => "screenshot", "ctrl+c" => "copy", "ctrl+v" => "paste", "ctrl+s" => "save", "ctrl+z" => "undo", "ctrl+home" => "scroll_top", "ctrl+end" => "scroll_bottom", n if n.strip_prefix("ctrl+").is_some_and(|n| t.contains(n)) => "go_to_tab", _ => return false },
        _ => false,
    }
}
fn as_wanted(want: &str, w: &[Wish]) -> bool { want.split('|').any(|one| { let parts: Vec<&str> = one.split('+').collect(); if one.contains("+app:") || one.contains("+vol:") || one.contains("+close:") { parts.len() == w.len() && parts.iter().zip(w).all(|(p, w)| fits(p, w)) } else { w.len() == 1 && fits(one, &w[0]) } }) }

/// What the app would work with: the first model's words if they are a command, otherwise the second opinion.
fn engine(v: &VoiceEngine, events: &Receiver<VoiceEvent>, x: &[f32], good: &dyn Fn(&str) -> bool) -> (Said, Wanted) {
    while events.try_recv().is_ok() {}
    v.feed(x, None, true);
    v.feed(&[0.0; 24000], None, true);
    let (mut said, mut open): (Vec<(u64, String, f32)>, _) = (vec![], false);
    let (mut wanted, mut late): (Wanted, _) = (None, 0.0);
    while let Ok(e) = events.recv_timeout(Duration::from_millis(if open { 6000 } else { 300 })) {
        EVENTS.lock().unwrap().push(json!(e));
        match e {
            VoiceEvent::SpeechStart { .. } => open = true,
            VoiceEvent::Rejected { .. } => open = false,
            VoiceEvent::Request { actions, ask, since_speech_end_ms, .. } => match &mut wanted {
                None => wanted = Some((actions, ask, since_speech_end_ms)),
                Some(w) => { w.0.extend(actions); w.1 = w.1.take().or(ask) }
            },
            VoiceEvent::Interruption { .. } => { INTERRUPTED.fetch_add(1, Relaxed); }
            VoiceEvent::Final { utterance, text, confidence, secondary, since_speech_end_ms, .. } => {
                if said.is_empty() { late = since_speech_end_ms }
                open = !secondary && confidence < UNCERTAIN;
                match said.last_mut() { Some((u, t, c)) if *u == utterance => if !good(t) { (*t, *c) = (text, confidence) }, _ => said.push((utterance, text, confidence)) }
            }
            _ => {}
        }
    }
    ((said.iter().map(|s| s.1.as_str()).collect::<Vec<_>>().join(" "), said.first().map_or(0.0, |s| s.2), late), wanted)
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let audio = std::env::var_os("HINDI_AUDIO").map_or_else(|| root.join("bench/audio/hindi"), PathBuf::from);
    let (dir, lang) = (Path::new(&a[0]), a[1].as_str());
    let brain = common::brain();
    // Dollars for one clip as measured, and for all; MOST can only lower that.
    const TURN: f64 = 0.006;
    let most = std::env::var("MOST").ok().and_then(|v| v.parse().ok()).unwrap_or(0.50f64).min(0.50);
    let (cloud, spent) = (a[0] == "cloud", std::cell::Cell::new(false));
    let model = if a[0] == "engine" || cloud {
        let (tx, rx) = channel();
        let v = VoiceEngine::start(VoiceConfig { model_dir: lang.into(), ..Default::default() }, move |e| if !matches!(e, VoiceEvent::Level { .. }) { let _ = tx.send(e); })?;
        anyhow::ensure!(matches!(rx.recv()?, VoiceEvent::Ready), "the engine did not start");
        v.set_vocabulary(common::APPS.iter().map(|s| s.to_string()).collect());
        if cloud {
            let key = std::fs::read_to_string(std::env::var_os("GEMINI_KEY_FILE").context("GEMINI_KEY_FILE is not set")?)?.trim_start_matches('\u{feff}').trim().to_owned();
            match std::env::var("CLOUD_URL") { Ok(u) => v.set_cloud_at(Some(key), &u), Err(_) => v.set_cloud(Some(key), "hi") }
        }
        v.set_busy(std::env::var_os("BUSY").is_some());
        Model::Engine(v, rx)
    } else if dir.join("conv_frontend.onnx").is_file() { Model::Qwen(qwen(dir)?) } else { Streaming::load(dir, 2).map(Model::Live).ok().filter(|_| lang != "-").map_or_else(|| Offline::load(dir, 2, "hi", false).map(Model::Whole), Ok)? };
    let tail = std::env::var("TAIL").map_or(Ok(0.3), |v| v.parse::<f32>())?;
    let hear = |file: &Path| -> Result<(Said, f64, f64, Wanted)> {
        let x = [&[0.0; 4800][..], &read_wav(file)?, &vec![0.0; (tail * 16e3) as usize]].concat();
        if cloud && let Model::Engine(v, _) = &model && (v.cloud_status().dollars + TURN > most || v.cloud_status().problem.is_some()) {
            if !spent.replace(true) { println!("stopped at {most} dollars or because of a problem: {:?}", v.cloud_status().problem) }
            return Ok(Default::default());
        }
        let (mut wanted, mut late) = (None, 0.0);
        let t = Instant::now();
        let h = match &model {
            Model::Live(m) => { let mut s = m.stream("", Some(lang)); let x = if std::env::var_os("TWICE").is_some() && x.len() < 16000 * 2 { [&x[..], &x[..]].concat() } else { x.clone() }; x.chunks(8000).for_each(|c| { s.accept(c); }); s.finish() }
            Model::Whole(m) => m.decode(&x, ""),
            Model::Qwen(m) => { let s = m.create_stream(); s.accept_waveform(RATE, &x); m.decode(&s); Hypothesis { text: s.get_result().map(|r| r.text).unwrap_or_default(), confidence: 1.0 } }
            Model::Engine(v, rx) => { let ((text, confidence, ms), w) = engine(v, rx, &x, &|t| common::acts(&common::signature(&common::say(&brain, t)))); (wanted, late) = (w, ms); Hypothesis { text, confidence } }
        };
        Ok(((h.text, h.confidence, late), t.elapsed().as_secs_f64(), x.len() as f64 / 16e3, wanted))
    };
    let show = a.len() > 3;
    let count: usize = a.get(2).map_or(Ok(60), |v| v.parse())?;
    let splits = std::env::var("SPLITS").unwrap_or("dev,heldout".into());
    let kinds = |kind: &str| std::env::var("KINDS").map_or(true, |k| k.contains(kind));
    if cloud {
        let chosen = |name: &str| splits.split(',').any(|s| ["stop", "devanagari", "hinglish"].iter().any(|k| kinds(k) && name.starts_with(&format!("{k}_{s}_"))));
        let clips = std::fs::read_dir(&audio)?.flatten().filter(|e| { let n = e.file_name().to_string_lossy().into_owned(); n.ends_with(".wav") && chosen(&n) }).count() + count;
        println!("at most {clips} clips, about {:.2} dollars; it stops at {most}", clips as f64 * TURN);
    }
    let (mut out, mut readings) = (json!({}), vec![]);
    for (kind, voices) in [("stop", &["r0", "r1", "r2"][..]), ("devanagari", &["rohan"]), ("hinglish", &["Heera", "Ravi"])] {
        if !kinds(kind) { continue }
        let voices: Vec<&str> = voices.iter().copied().filter(|v| std::env::var("KINDS").map_or(true, |k| !k.contains('/') || k.contains(v))).collect();
        for split in splits.split(',') {
            if !audio.join(format!("{kind}_{split}.txt")).is_file() { continue }
            let list = |ext: &str| std::fs::read_to_string(audio.join(format!("{kind}_{split}.{ext}")));
            let (text, want) = (list("txt")?, list("want")?);
            let (mut reacted, mut ignored, mut asked_for_nothing, mut delays) = (0, 0, 0, vec![]);
            // Commands that ran right, other commands that ran, and the same when the brain gets the written text.
            let (mut n, mut still, mut silent, mut right, mut wrong, mut ideal, mut e, mut total, mut took, mut length) = (0, 0, 0, 0, 0, 0, 0, 0, 0.0, 0.0);
            for v in &voices {
                for (i, (text, want)) in text.lines().zip(want.lines()).enumerate() {
                    let judge = |said: &str| { let got = common::signature(&common::say(&brain, said)).replace(":chrome", ":fg"); (want.replace(":chrome", ":fg").split('|').any(|w| w == got || w == "-" && !common::acts(&got)), common::acts(&got), got) };
                    if spent.get() { break }
                    let ((heard, p, late), t, s, wanted) = hear(&audio.join(format!("{kind}_{split}_{v}_{i}.wav")))?;
                    if spent.get() { break }
                    let (mut ok, mut acts, mut got) = judge(&heard);
                    if let Some((actions, ask, delay)) = &wanted {
                        reacted += 1;
                        if !actions.is_empty() || ask.is_some() { delays.push(f64::from(*delay)) }
                        // Yes and no are not asked of it, and a "-" is also right when the assistant gets it.
                        ok = if want == "-" || want == "control:approve" || want == "control:deny" { actions.is_empty() } else { as_wanted(want, actions) };
                        acts = !actions.is_empty();
                        got = format!("{} {}", actions.iter().map(|w| format!("{} {}", w.action, w.target)).collect::<Vec<_>>().join(" + "), ask.as_ref().map_or(String::new(), |a| format!("ask: {a}")));
                        if want == "-" { if ask.is_some() { asked_for_nothing += 1 } }
                        else if !ok && !acts && ask.is_none() { ignored += 1 }
                    }
                    if wanted.is_none() && late > 0.0 { delays.push(f64::from(late)) }
                    n += 1; right += ok as usize; wrong += (!ok && acts) as usize; ideal += judge(text).0 as usize; took += t; length += s;
                    let saved = !ok && !acts && match &wanted { Some((_, ask, _)) => ask.as_ref().is_some_and(|a| recoverable(text, a) || recoverable(text, &heard)), None => recoverable(text, &heard) };
                    still += saved as usize; silent += heard.trim().is_empty() as usize;
                    readings.push(json!([kind, split, v, text, heard, want, got, if ok { "right" } else if acts { "wrong" } else if saved { "recoverable" } else { "lost" }, std::mem::take(&mut *EVENTS.lock().unwrap())]));
                    let (r, h) = (words(text), words(&heard));
                    e += strsim::generic_levenshtein(&r, &h); total += r.len();
                    if show && !ok && split == "dev" { println!("  {text} | {p:.2} {heard} | want {want}, got {got}") }
                }
            }
            let mut v = json!({ "clips": n, "right_command": right, "right_or_recoverable": right + still, "nothing_heard": silent, "wrong_command_ran": wrong, "right_from_written_text": ideal, "seconds_per_second": (took / length * 100.0).round() / 100.0 });
            let d = summarize("ms", delays);
            if matches!(model, Model::Engine(..)) { v["answer_after_speech"] = json!({ "n": d.count, "p50": d.p50_ms.round(), "p95": d.p95_ms.round() }) }
            if cloud { v["gemini_answered"] = json!(reacted); v["commands_ignored"] = json!(ignored); v["non_commands_given_to_the_assistant"] = json!(asked_for_nothing) }
            // Hinglish may come back in either script, so words cannot be compared there.
            if kind == "devanagari" { v["wer"] = json!((e as f64 / total as f64 * 1000.0).round() / 1000.0) }
            if matches!(model, Model::Engine(..)) { v["interruptions"] = json!(INTERRUPTED.swap(0, Relaxed)) }
            println!("{kind} {split}: {v}");
            out[format!("synthetic {kind} {split}")] = v;
        }
    }
    let (mut n, mut e, mut total) = (0, 0, 0);
    let rows = std::fs::read_to_string(audio.join("fleurs.tsv"))?;
    let rows: Vec<Vec<&str>> = rows.lines().map(|l| l.split('\t').collect()).collect();
    for r in rows.iter().step_by((rows.len() / count.max(1)).max(1)).take(count) {
        let ((heard, ..), ..) = hear(&audio.join("fleurs").join(r[1]))?;
        if spent.get() { break }
        let (want, h) = (words(r[3]), words(&heard));
        n += 1; total += want.len(); e += strsim::generic_levenshtein(&want, &h);
        if show && n <= 5 { println!("  {} | {heard}", r[3]) }
    }
    if n > 0 { let v = json!({ "clips": n, "wer": (e as f64 / total.max(1) as f64 * 1000.0).round() / 1000.0 });
    println!("fleurs real: {v}");
    out["real fleurs"] = v; }
    out["peak_ram_mb"] = json!(peak_mb().round());
    println!("peak {} MB", out["peak_ram_mb"]);
    if cloud && let Model::Engine(v, _) = &model { let s = v.cloud_status(); println!("{s:?}"); out["cloud"] = json!(s) }
    let label = if cloud { "cloud".into() } else if a[0] == "engine" { if std::env::var_os("BUSY").is_some() { "engine, task running".into() } else { "engine".into() } } else { format!("{} {lang}{}", dir.file_name().unwrap().to_string_lossy(), if std::env::var_os("TWICE").is_some() { " short clips twice" } else { "" }) };
    // Every reading, to look at and to judge by hand.
    let list = audio.join(format!("heard {label} {}.jsonl", std::env::var("KINDS").unwrap_or("all".into()).replace('/', " ")));
    std::fs::write(list, readings.iter().map(|r| r.to_string() + "\n").collect::<String>())?;
    let file = root.join("bench/voice/results.json");
    let mut all: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
    for (k, v) in out.as_object().unwrap() { all["hindi"][&label][k] = v.clone() }
    Ok(std::fs::write(file, serde_json::to_string_pretty(&all)?)?)
}
