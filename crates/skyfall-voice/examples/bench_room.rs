//! One command in a room where something else is heard too, in real time, with and without a voice profile of the speaker.
//!   bench_room <tune|held> <part> <parts> [condition]...     one JSON line per scene; `ONLY=hinglish` keeps one set
//! The television is a voice of the AMI meetings and the music is MUSIC (a WAV file), both 10 dB below the speaker and both
//! going on for six seconds after the command. A profile comes from other recordings of the same person, never the one played.
use anyhow::{Context, Result};
use serde_json::{Value, json};
use skyfall_core::{VoiceConfig, VoiceEvent};
use skyfall_voice::{UNCERTAIN, VoiceEngine, asr::{RATE, read_wav}, speaker::{Speaker, average}};
use std::{collections::BTreeMap, path::{Path, PathBuf}, sync::mpsc, time::{Duration, Instant}};

const SECOND: usize = RATE as usize;
const WORDS: &[&str] = &["Chrome", "Gmail", "Notepad", "Spotify", "WhatsApp", "YouTube", "Visual Studio Code", "Calculator", "Bluetooth", "Settings", "File Explorer", "Microsoft Edge", "Outlook",
    "Excel", "PowerPoint", "Word", "Teams", "Slack", "Discord", "Zoom", "Photoshop", "Premiere Pro", "Blender", "OBS Studio", "Steam", "VLC", "Telegram", "Paint", "Snipping Tool", "Terminal", "Rahul", "Priya"];

fn root() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("../..") }
fn rms(x: &[f32]) -> f32 { (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt() }
/// Loudness of the louder half, which is the speech in it.
fn loud(x: &[f32]) -> f32 { let mut e: Vec<f32> = x.chunks(512).map(rms).collect(); e.sort_by(f32::total_cmp); rms(&e[e.len() / 2..]) }
fn to(x: &[f32], level: f32) -> Vec<f32> { let g = level / loud(x).max(1e-6); x.iter().map(|v| v * g).collect() }

/// Consonants only, because Hinglish has no fixed script or spelling.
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
fn sounds(s: &str) -> Vec<String> {
    s.to_lowercase().replace(['\'', '’'], "").split(|c: char| !(c.is_alphanumeric() || ('\u{900}'..='\u{97f}').contains(&c))).filter(|w| !w.is_empty()).map(sound).collect()
}
fn errors(a: &[String], b: &[String]) -> usize { strsim::generic_levenshtein(&a.to_vec(), &b.to_vec()) }

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (split, part, parts): (&str, usize, usize) = (&a[0], a[1].parse()?, a[2].parse()?);
    let mut all: Vec<Value> = vec![];
    for m in ["manifest.json", "manifest_synthetic.json"] { all.extend(serde_json::from_str::<Vec<Value>>(&std::fs::read_to_string(root().join("bench/voice").join(m))?)?) }
    all.retain(|c| c["split"] == split);
    let wav = |c: &Value| read_wav(&root().join("bench/audio").join(c["file"].as_str().unwrap()));
    // The part of each meeting in which its voice talks most.
    let tv = all.iter().filter(|c| c["set"] == "meeting").map(|c| { let x = wav(c)?; let n = 20 * SECOND; Ok(x.chunks_exact(n).max_by_key(|x| x.chunks(512).filter(|f| rms(f) > 0.01).count()).unwrap().to_vec()) }).collect::<Result<Vec<_>>>()?;
    let song = read_wav(Path::new(&std::env::var("MUSIC").context("MUSIC names a WAV file")?))?[10 * SECOND..30 * SECOND].to_vec();

    let model_dir = root().join("models").to_string_lossy().into_owned();
    let speaker = Speaker::load(&Path::new(&model_dir).join("speaker.onnx"))?;
    let (tx, events) = mpsc::channel();
    let engine = VoiceEngine::start(VoiceConfig { model_dir, ..Default::default() }, move |e| { let _ = tx.send((Instant::now(), e)); })?;
    while !matches!(events.recv_timeout(Duration::from_secs(120))?.1, VoiceEvent::Ready) {}
    engine.set_vocabulary(WORDS.iter().map(|s| s.to_string()).collect());

    let mut scenes = vec![];
    for (set, count) in [("synthetic", 6), ("hinglish", 4), ("indian_english", 3)] {
        if std::env::var("ONLY").is_ok_and(|o| o != set) { continue }
        let clips: Vec<&Value> = all.iter().filter(|c| c["set"] == set && !["ruko", "stop", "wait", "ruko ruko"].contains(&c["text"].as_str().unwrap())).collect();
        for (i, c) in clips.iter().step_by((clips.len() / count).max(1)).take(count).enumerate() {
            for how in ["clean", "tv", "music", "next", "stranger"] { for known in [false, true] {
                // Enough of each to compare, in ten minutes.
                if how == "stranger" && i > 1 || how == "music" && i % 2 > 0 || !known && (how != "tv" || std::env::var_os("KNOWN").is_some()) { continue }
                if a.len() < 4 || a[3..].iter().any(|h| h == how) { scenes.push((set, i, *c, how, known)) }
            } }
        }
    }
    // The second model is loaded by the first doubtful sentence, which is not what is measured here.
    let warm = all.iter().find(|c| c["set"] == "hinglish").unwrap();
    engine.feed(&wav(warm)?, None, true);
    engine.feed(&vec![0.0; 6 * SECOND], None, true);
    std::thread::sleep(Duration::from_secs(4));
    while events.try_recv().is_ok() {}
    for (_, (set, i, c, how, known)) in scenes.into_iter().enumerate().filter(|s| s.0 % parts == part) {
        let mut others: Vec<Vec<f32>> = vec![];
        for o in all.iter().filter(|o| o["set"] == c["set"] && o["speaker"] == c["speaker"] && o["file"] != c["file"]).take(10) { others.push(wav(o)?) }
        let voices: Vec<_> = others.concat().chunks(3 * SECOND / 2).filter_map(|x| speaker.embed(x)).collect();
        engine.set_speaker(known.then(|| average(&voices, -1.0)).flatten());
        if std::env::var_os("KDEBUG").is_some() { eprintln!("== {} {how} {known}", c["text"]) }
        let own = to(&wav(c)?, 0.1);
        let room: Vec<f32> = { let mut s = 1u32; (0..(own.len() + 10 * SECOND)).map(|_| { s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (s >> 16) as f32 / 65_536.0 * 0.002 - 0.001 }).collect() };
        let (talk, begin) = (&tv[i % tv.len()], 3 * SECOND);
        let end = begin + own.len();
        let mut x = room[..end + if how == "clean" { 5 * SECOND / 2 } else { 6 * SECOND }].to_vec();
        let mut add = |y: &[f32], at: usize| x[at..].iter_mut().zip(y).for_each(|(a, b)| *a = (*a + b).clamp(-1.0, 1.0));
        if how != "stranger" { add(&own, begin) }
        match how {
            "tv" => add(&to(talk, 0.0316), 0),
            "music" => add(&to(&song, 0.0316), 0),
            // Somebody who answers, almost as loud.
            "next" => add(&to(talk, 0.07), end + SECOND / 5),
            "stranger" => add(&to(talk, 0.07), 0),
            _ => {}
        }
        // Nothing of the scene before is left, also no turn that its last sound opened.
        engine.feed(&[0.0; 512 * 94], None, false);
        while events.recv_timeout(Duration::from_millis(1500)).is_ok() {}
        // At the pace of a microphone, except that the sound waits for the engine, so that a slow PC does not hear less. A time is the
        // place in the sound plus the work since then.
        let (mut finals, mut open) = (BTreeMap::<u64, (f64, String, bool)>::new(), BTreeMap::<u64, bool>::new());
        let (mut starts, mut refused, mut sent) = (0, vec![], Instant::now());
        let mut take = |t: Instant, e: VoiceEvent, at: f64, sent: Instant| {
            // What the scene before left behind does not count.
            if let VoiceEvent::Final { utterance, .. } | VoiceEvent::Rejected { utterance, .. } = &e && !open.contains_key(utterance) { return open.values().any(|o| *o) }
            if std::env::var_os("KDEBUG").is_some() && !matches!(e, VoiceEvent::Level { .. }) { eprintln!("   {at:.2} {e:?}") } match e {
            VoiceEvent::SpeechStart { utterance } => { starts += 1; open.insert(utterance, true); true }
            VoiceEvent::Rejected { utterance, reason } => { refused.push(reason); open.insert(utterance, false); open.values().any(|o| *o) }
            VoiceEvent::Final { utterance, text, confidence, secondary, .. } => {
                open.insert(utterance, !secondary && confidence < UNCERTAIN);
                finals.insert(utterance, (at + (t - sent).as_secs_f64(), text, secondary));
                open.values().any(|o| *o)
            }
            _ => open.values().any(|o| *o),
        } };
        let mut at = 0.0f64;
        for (i, frame) in x.chunks_exact(512).enumerate() {
            std::thread::sleep((sent + Duration::from_millis(32)).saturating_duration_since(Instant::now()));
            sent = Instant::now();
            at = ((i + 1) * 512) as f64 / 16e3 - end as f64 / 16e3;
            engine.feed(frame, None, false);
            loop {
                let (t, e) = events.recv_timeout(Duration::from_secs(20))?;
                let level = matches!(e, VoiceEvent::Level { .. });
                take(t, e, at, sent);
                if level { break }
            }
        }
        // Whatever is still open now took more than six seconds. This drops it, and never opens the microphone.
        engine.train(true); engine.train(false); engine.feed(&[0.0; 512], None, false);
        while let Ok((t, e)) = events.recv_timeout(Duration::from_secs(5)) { if !take(t, e, at, sent) { break } }
        let want = sounds(c["text"].as_str().unwrap());
        let best = finals.values().min_by_key(|f| errors(&want, &sounds(&f.1)));
        let got: Vec<String> = finals.values().flat_map(|f| sounds(&f.1)).collect();
        // The part of everything heard that fits the command best; the rest is background taken for speech.
        let fit = (0..=got.len()).flat_map(|i| (i..=got.len()).map(move |j| (i, j))).min_by_key(|(i, j)| (errors(&want, &got[*i..*j]), j - i)).unwrap();
        println!("{}", json!({ "set": set, "how": how, "profile": known, "file": c["file"], "text": c["text"], "words": want.len(), "missed": errors(&want, &got[fit.0..fit.1]), "extra": got.len() - (fit.1 - fit.0),
            "understood": finals.values().any(|f| sounds(&f.1).concat() == want.concat()), "ms": best.map(|f| (f.0 * 1e3).round()), "second": best.map(|f| f.2), "starts": starts, "refused": refused, "finals": finals.values().map(|f| json!([(f.0 * 100.0).round() / 100.0, f.1])).collect::<Vec<_>>() }));
    }
    Ok(())
}
