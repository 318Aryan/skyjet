//! The whole engine on WAV audio. Needs the models from scripts/get-models.ps1; the microphone stays closed.
use skyfall_core::{VoiceConfig, VoiceEvent as E};
use skyfall_voice::{VoiceEngine, asr::read_wav};
use std::{path::Path, sync::mpsc::{Receiver, channel}, time::Duration};

fn root() -> &'static Path { Path::new(env!("CARGO_MANIFEST_DIR")) }

fn engine() -> Option<(VoiceEngine, Receiver<E>)> {
    let models = root().join("../../models");
    if !models.join("speech/tokens.txt").is_file() { eprintln!("SKIPPED: run scripts/get-models.ps1 first"); return None }
    let (tx, rx) = channel();
    let cfg = VoiceConfig { model_dir: models.to_string_lossy().into_owned(), secondary_enabled: false, ..Default::default() };
    let v = VoiceEngine::start(cfg, move |e| { let _ = tx.send(e); }).unwrap();
    assert!(matches!(rx.recv_timeout(Duration::from_secs(120)).unwrap(), E::Ready));
    Some((v, rx))
}
/// Events until the utterance is over.
fn outcome(rx: &Receiver<E>) -> Vec<E> {
    let mut out = vec![];
    while let Ok(e) = rx.recv_timeout(Duration::from_secs(20)) {
        let over = matches!(e, E::Final { .. } | E::Rejected { .. });
        if !matches!(e, E::Level { .. }) { out.push(e) }
        if over { return out }
    }
    panic!("no end of utterance after {out:?}")
}

#[test]
fn listens_interrupts_and_ignores_playback() {
    let Some((v, rx)) = engine() else { return };
    let x = read_wav(&root().join("tests/data/arctic_aup_a0035.wav")).unwrap();
    let quiet = vec![0.0; 24_000];
    let text = |e: &[E]| match e.last() { Some(E::Final { text, .. }) => text.to_lowercase(), other => panic!("{other:?}") };

    v.feed(&x, None, true); v.feed(&quiet, None, true);
    let e = outcome(&rx);
    assert!(matches!(e[0], E::SpeechStart { utterance: 1 }));
    assert!(matches!(e[1], E::Partial { .. }));
    assert!(!e.iter().any(|e| matches!(e, E::Interruption { .. })));
    let plain = text(&e);
    assert!(plain.split_whitespace().count() > 4, "{plain}");

    // Push-to-talk: the key is released right after the last word.
    v.feed(&x, None, false); v.end_utterance(); v.feed(&quiet[..4000], None, false);
    assert_eq!(text(&outcome(&rx)).split_whitespace().count(), plain.split_whitespace().count());

    v.set_busy(true);
    v.feed(&quiet, None, false); v.feed(&x, None, true); v.feed(&quiet, None, true);
    let e = outcome(&rx);
    let at = |f: fn(&E) -> bool| e.iter().position(f).unwrap_or_else(|| panic!("{e:?}"));
    assert!(at(|e| matches!(e, E::Interruption { .. })) < at(|e| matches!(e, E::Partial { .. })), "nothing is shown before it counts");

    // The same voice from the loudspeakers: quieter and 80 ms late in the microphone.
    let echo: Vec<f32> = (0..x.len()).map(|i| i.checked_sub(1280).map_or(0.0, |j| x[j] * 0.3)).collect();
    v.feed(&quiet, None, false); v.feed(&echo, Some(&x), true); v.feed(&quiet, None, true);
    let e = outcome(&rx);
    assert!(matches!(e.last(), Some(E::Rejected { reason, .. }) if reason == "playback"), "{e:?}");
    assert_eq!(e.len(), 2, "{e:?}");

    assert!(v.enroll_speaker(5.0).is_err(), "the microphone is off");
    assert!(!v.input_devices().unwrap().iter().any(|d| d.id.is_empty()));
}

/// Push-to-talk as the app does it: `end_utterance` when the key goes up, the microphone off 200 ms later.
#[test]
fn a_released_key_keeps_the_last_word_and_reports_once() {
    let Some((v, rx)) = engine() else { return };
    let x = read_wav(&root().join("tests/data/arctic_aup_a0035.wav")).unwrap();
    let end = x.chunks(160).rposition(|c| c.iter().any(|s| s.abs() > 0.02)).unwrap() * 160 + 160;
    let press = |said: &[f32], after: &[f32]| {
        v.feed(said, None, true); v.end_utterance(); v.feed(after, None, true); v.set_listening(false);
        std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(4)).ok()).filter(|e| !matches!(e, E::Level { .. })).collect::<Vec<_>>()
    };
    let words = |e: &[E]| {
        assert_eq!(e.iter().filter(|e| matches!(e, E::SpeechStart { .. })).count(), 1, "{e:?}");
        assert!(matches!(e.last(), Some(E::Final { .. })) && e.iter().filter(|e| matches!(e, E::Final { .. } | E::Rejected { .. })).count() == 1, "{e:?}");
        match e.last() { Some(E::Final { text, .. }) => split(text), _ => unreachable!() }
    };
    let quiet = [0.0; 16_000];
    let full = words(&press(&[&x[..end], &quiet[..]].concat(), &quiet[..3200]));
    assert!(full.len() > 4, "{full:?}");
    // The key goes up with the last word, just before its end, and well after it.
    assert_eq!(words(&press(&x[..end], &quiet[..3200])), full);
    assert_eq!(words(&press(&x[..end - 1280], &[&x[end - 1280..end], &quiet[..1920]].concat())), full);
    assert_eq!(words(&press(&[&x[..end], &quiet[..4800]].concat(), &quiet[..3200])), full);
    // Still talking when the microphone goes off: one result, and the rest of the sentence starts nothing new.
    words(&press(&x[..end / 2], &x[end / 2..end / 2 + 3200]));
    // Too short for a word, and silent.
    for tap in [&x[8000..8800], &quiet[..800]] {
        let e = press(tap, &quiet[..3200]);
        assert!(e.iter().filter(|e| matches!(e, E::Final { .. } | E::Rejected { .. })).count() <= 1, "{e:?}");
        assert_eq!(e.iter().any(|e| matches!(e, E::SpeechStart { .. })), e.iter().any(|e| matches!(e, E::Final { .. } | E::Rejected { .. })), "{e:?}");
    }
}
fn split(s: &str) -> Vec<String> { s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect() }

#[test]
fn missing_models_are_an_error_at_start() {
    let cfg = VoiceConfig { model_dir: "Z:/nowhere".into(), ..Default::default() };
    assert!(VoiceEngine::start(cfg, |_| ()).err().unwrap().to_string().contains("get-models"));
}

/// Opens the real microphone and speaks aloud. Nothing is stored. Run with `--ignored`.
#[test]
#[ignore = "uses the real microphone and speakers"]
fn live_devices() {
    let Some((v, rx)) = engine() else { return };
    let count = |ms: u64| { std::thread::sleep(Duration::from_millis(ms)); rx.try_iter().inspect(|e| if !matches!(e, E::Level { .. }) { println!("{e:?}") }).filter(|e| matches!(e, E::Level { .. })).count() };
    println!("{:?}", v.input_devices().unwrap().iter().map(|d| &d.name).collect::<Vec<_>>());
    v.set_listening(true);
    assert!(count(2000) > 30, "no sound arrived");
    v.speak("This is a short test of my own voice. I will stop speaking in the middle of this second sentence, because I was told to.");
    let mut events = vec![];
    while !matches!(events.last(), Some(E::SpeakingStarted)) { events.push(rx.recv_timeout(Duration::from_secs(5)).unwrap()) }
    count(3500);
    let t = std::time::Instant::now();
    v.stop_speaking();
    loop { if matches!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), E::SpeakingFinished) { break } }
    println!("speech stopped after {:?}", t.elapsed());
    v.set_listening(false);
    count(500);
    assert_eq!(count(1000), 0, "sound still arrives after listening was switched off");
}

const fn shareable<T: Send + Sync>() {}
const _: () = shareable::<VoiceEngine>();
