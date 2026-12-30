//! Asks Gemini Live what spoken words point at in a picture, with and without the picture. Sends the clips and pictures to Google.
//! bench_video <folder with cases.tsv: wav, jpg, expected text on the screen or "-"> ; the key is read from GEMINI_KEY_FILE.
use skyfall_voice::{asr::read_wav, cloud::{Cloud, News, Order, URL}};
use std::{sync::mpsc::{Receiver, channel}, thread::sleep, time::{Duration, Instant}};

fn main() -> anyhow::Result<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("a folder"));
    let key = std::fs::read_to_string(std::env::var("GEMINI_KEY_FILE")?)?.trim().to_owned();
    let (tx, rx) = channel();
    let c = Cloud::start(move |u, n| { let _ = tx.send((u, n)); }, |t| println!("TROUBLE {t}"))?;
    c.send(Order::Key(Some(key), URL.into()));
    let cases = std::fs::read_to_string(dir.join("cases.tsv"))?;
    let mut u = 0;
    for see in [true, false].into_iter().filter(|s| *s || std::env::var("BOTH").is_ok()) {
        c.send(Order::See(see));
        let (mut right, mut wrong, mut times) = (0, 0, vec![]);
        for l in cases.lines().filter(|l| !l.is_empty()) {
            let [wav, jpg, want] = l.split('\t').collect::<Vec<_>>()[..] else { anyhow::bail!("{l}") };
            u += 1;
            let (point, ask, heard, ms, sent) = turn(&c, &rx, u, &read_wav(&dir.join(wav))?, std::fs::read(dir.join(jpg))?)?;
            // Every sentence is a request, so without a point it must still be handed on.
            let ok = (want != "-" || !ask.is_empty()) && point.trim().eq_ignore_ascii_case(if want == "-" { "" } else { want });
            if ok { right += 1 } else if !point.is_empty() { wrong += 1 }
            times.push(ms);
            println!("{} see={see} pictures={sent} {ms:4} ms | {heard:?} -> {ask:?} at {point:?}, wanted {want:?}", if ok { "ok  " } else { "MISS" });
            sleep(Duration::from_millis(1200));
        }
        times.sort_unstable();
        println!("== see={see}: {right} right, {wrong} pointed at something else, of {}; answer after the end of speech P50 {} ms, most {} ms; about ${:.3} so far at paid prices\n", times.len(), times[times.len() / 2], times.last().unwrap(), c.status().dollars);
    }
    Ok(())
}

type Answer = (String, String, String, u128, u32);
/// Speaks at real speed and shows the picture once a second, like the app.
fn turn(c: &Cloud, rx: &Receiver<(u64, News)>, u: u64, pcm: &[f32], jpg: Vec<u8>) -> anyhow::Result<Answer> {
    let (mut last, mut sent): (Option<Instant>, u32) = (None, 0);
    let mut show = || if c.watching() && last.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) { last = Some(Instant::now()); sleep(Duration::from_millis(150)); c.send(Order::Picture(Some(jpg.clone()))); sent += 1; };
    let start = Instant::now();
    for (n, p) in pcm.chunks(1600).enumerate() {
        c.send(Order::Audio(u, p.to_vec()));
        show();
        sleep(Duration::from_millis(100 * (n as u64 + 1)).saturating_sub(start.elapsed()));
    }
    c.send(Order::Ask(u));
    let end = Instant::now();
    let mut heard = String::new();
    loop {
        show();
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok((n, News::Heard(w))) if n == u => heard = w,
            Ok((n, News::Wants(a, ask))) if n == u => {
                let point = a.iter().find(|w| w.action == "point").map(|w| w.target.clone()).unwrap_or_default();
                let other: Vec<_> = a.iter().filter(|w| w.action != "point").map(|w| format!("[{} {}]", w.action, w.target)).collect();
                return Ok((point, ask.unwrap_or_default() + &other.join(""), heard, end.elapsed().as_millis(), sent));
            }
            Ok((n, News::Lost)) if n == u => anyhow::bail!("no answer: {:?}", c.status().problem),
            _ if end.elapsed() > Duration::from_secs(12) => anyhow::bail!("no answer in time"),
            _ => {}
        }
    }
}
