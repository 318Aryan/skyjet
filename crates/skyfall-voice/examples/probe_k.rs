use skyfall_voice::{asr::*, speaker::*};
use std::{collections::BTreeMap, path::Path};
const A: &str = "D:/skyfall/bench/audio/";
const M: &str = "D:/skyfall/models/";
fn wav(f: &str) -> Vec<f32> { read_wav(Path::new(&if f.contains(':') { f.to_owned() } else { format!("{A}{f}") })).unwrap() }
fn rms(x: &[f32]) -> f32 { (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt() }
/// Level of the speech only: the louder half of the 32 ms frames.
fn loud(x: &[f32]) -> f32 { let mut e: Vec<f32> = x.chunks(512).map(rms).collect(); e.sort_by(f32::total_cmp); let n = e.len() / 2; rms(&e[n..]) }
fn main() {
    let split = std::env::args().nth(1).unwrap(); let what = std::env::args().nth(2).unwrap();
    let mut all: Vec<serde_json::Value> = vec![];
    for m in ["manifest", "manifest_synthetic"] { all.extend(serde_json::from_str::<Vec<serde_json::Value>>(&std::fs::read_to_string(format!("bench/voice/{m}.json")).unwrap()).unwrap()) }
    all.retain(|c| c["split"] == split.as_str());
    let of = |s: &str| all.iter().filter(|c| c["set"] == s).map(|c| (c["file"].as_str().unwrap().to_owned(), c["speaker"].as_str().unwrap_or("").to_owned(), c["text"].as_str().unwrap_or("").to_owned())).collect::<Vec<_>>();
    let tv: Vec<Vec<f32>> = of("meeting").iter().map(|c| wav(&c.0)).collect();
    // The busiest 20 s of each meeting voice, so that a television really talks.
    let tv: Vec<Vec<f32>> = tv.iter().map(|x| { let n = 16000 * 20; let i = (0..x.len() / n).max_by_key(|i| x[i * n..(i + 1) * n].chunks(512).filter(|f| rms(f) > 0.01).count()).unwrap(); x[i * n..(i + 1) * n].to_vec() }).collect();
    let song = wav(&format!("C:/Users/Aryan/AppData/Local/Temp/claude/s/692690323076/scratchpad/noise/music/{}.wav", if split == "tune" { "tune_vibe" } else { "held_song" }));
    let mix = |x: &[f32], b: &[f32], db: f32| { let g = loud(x) / loud(&b[..x.len().min(b.len())]) * 10f32.powf(-db / 20.0); x.iter().zip(b.iter().cycle()).map(|(a, b)| (a + b * g).clamp(-1.0, 1.0)).collect::<Vec<f32>>() };
    if what == "voice" {
        let m = Speaker::load(Path::new(&format!("{M}speaker.onnx"))).unwrap();
        let mut by: BTreeMap<String, Vec<Vec<f32>>> = BTreeMap::new();
        for s in ["indian_english", "hinglish"] { for c in of(s) { by.entry(format!("{s} {}", c.1)).or_default().push(wav(&c.0)) } }
        let mut rows: BTreeMap<String, Vec<f32>> = BTreeMap::new();
        for (who, v) in &by {
            if v.len() < 2 { continue }
            let set = who.split(' ').next().unwrap();
            let half = v.len().div_ceil(2);
            let lines: Vec<Vec<f32>> = if half < 4 { v[..half].concat().chunks(32000).filter(|c| c.len() > 16000).map(|c| m.embed(c).unwrap()).collect() } else { v[..half].iter().map(|c| m.embed(c).unwrap()).collect() };
            let mut p: Vec<f32> = (0..lines[0].len()).map(|i| lines.iter().map(|e| e[i]).sum()).collect(); let n = p.iter().map(|x| x * x).sum::<f32>().sqrt(); p.iter_mut().for_each(|x| *x /= n);
            let mine = &v[half..];
            let others: Vec<Vec<f32>> = by.iter().filter(|b| b.0 != who).map(|b| b.1[0].clone()).collect();
            for (len, name) in [(12800, "0.8"), (16000, "1.0"), (24000, "1.5"), (32000, "2.0")] {
                let mut add = |k: &str, x: &[f32]| { let top = loud(x); for w in x.windows(len).step_by(8000) { if w.chunks(512).filter(|f| rms(f) > top * 0.15).count() * 512 < len * 7 / 10 { continue } if let Some(e) = m.embed(w) { rows.entry(format!("{name} {set:<14} {k}")).or_default().push(similarity(&p, &e)) } } };
                for (i, x) in mine.iter().enumerate() {
                    add("own clean", x);
                    for db in [10.0, 5.0, 0.0] { add(&format!("own +tv {db}"), &mix(x, &tv[i % tv.len()], db)); add(&format!("own +song {db}"), &mix(x, &song[16000 * 10..], db)) }
                }
                for t in &tv { add("tv", &t[..16000 * 12]) }
                add("song", &song[16000 * 10..16000 * 30]);
                for o in others.iter().take(6) { add("other", o) }
            }
        }
        for (k, mut v) in rows { v.sort_by(f32::total_cmp); let q = |p: f32| v[((v.len() - 1) as f32 * p) as usize]; println!("{k:<36} n={:<4} p2 {:.2} p10 {:.2} p50 {:.2} p90 {:.2} p98 {:.2} | below .15 {:.2} .20 {:.2} .25 {:.2} .30 {:.2} .35 {:.2}", v.len(), q(0.02), q(0.1), q(0.5), q(0.9), q(0.98), [0.15, 0.2, 0.25, 0.3, 0.35].map(|t| v.iter().filter(|x| **x < t).count() as f32 / v.len() as f32)[0], v.iter().filter(|x| **x < 0.2).count() as f32 / v.len() as f32, v.iter().filter(|x| **x < 0.25).count() as f32 / v.len() as f32, v.iter().filter(|x| **x < 0.3).count() as f32 / v.len() as f32, v.iter().filter(|x| **x < 0.35).count() as f32 / v.len() as f32) }
    } else if what == "beam" {
        let load = |beam| Offline::load(Path::new(&format!("{M}speech")), 2, "", beam).unwrap();
        let (a, g) = (load(true), load(false));
        let hot = a.hotwords(&["Chrome", "Gmail", "Notepad", "Spotify", "WhatsApp", "YouTube", "Visual Studio Code", "Calculator", "Bluetooth", "Settings", "File Explorer", "Microsoft Edge", "Outlook", "Excel", "PowerPoint", "Word", "Teams", "Slack", "Discord", "Zoom", "Photoshop", "Telegram", "Paint", "Terminal", "Rahul", "Priya"].map(String::from));
        for set in ["synthetic", "indian_english"] { for (i, c) in of(set).iter().enumerate() {
            if i % 3 != 1 { continue }
            let x = wav(&c.0);
            for (how, y) in [("tv10", mix(&x, &tv[i % tv.len()], 10.0)), ("song10", mix(&x, &song[160000..], 10.0))] {
                let y = [&y[..], &[0.0; 4800]].concat();
                let r: Vec<_> = [("beam+hot", a.decode(&y, &hot)), ("beam", a.decode(&y, "")), ("greedy", g.decode(&y, "")), ("beam+hot padded", a.decode(&[&[0.0; 8000][..], &y].concat(), &hot))].into_iter().map(|(n, h)| serde_json::json!([n, h.text, h.confidence])).collect();
                println!("{}", serde_json::json!({"set": set, "how": how, "file": c.0, "ref": c.2, "b": r}));
            }
        } }
    } else {
        let a = Offline::load(Path::new(&format!("{M}speech")), 2, "", true).unwrap();
        let b = Streaming::load(Path::new(&format!("{M}hinglish")), 2).unwrap();
        let hot = a.hotwords(&["Chrome", "Gmail", "Notepad", "Spotify", "WhatsApp", "YouTube", "Visual Studio Code", "Calculator", "Bluetooth", "Settings", "File Explorer", "Microsoft Edge", "Outlook", "Excel", "PowerPoint", "Word", "Teams", "Slack", "Discord", "Zoom", "Photoshop", "Telegram", "Paint", "Terminal", "Rahul", "Priya"].map(String::from));
        for set in ["synthetic", "hinglish", "indian_english"] { for (i, c) in of(set).iter().enumerate() {
            if what == "quick" && set == "indian_english" && i % 2 == 1 { continue }
            let x = wav(&c.0);
            for (how, y) in [("clean", x.clone()), ("tv10", mix(&x, &tv[i % tv.len()], 10.0))] {
                let t = std::time::Instant::now(); let h = a.decode(&[&y[..], &[0.0; 4800]].concat(), &hot); let ta = t.elapsed().as_millis();
                let t = std::time::Instant::now(); let mut r = vec![]; for l in ["auto", "hi-IN", "en-US"] { let mut s = b.stream("", Some(l)); s.accept(&y); let h = s.finish(); r.push(serde_json::json!([l, h.text, h.confidence])) } let tb = t.elapsed().as_millis() / 3;
                println!("{}", serde_json::json!({"set": set, "how": how, "file": c.0, "ref": c.2, "a": [h.text, h.confidence], "b": r, "ms": [ta, tb]}));
            }
        } }
    }
}
