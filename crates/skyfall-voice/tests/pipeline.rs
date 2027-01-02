//! The whole engine on WAV audio. Needs the models from scripts/get-models.ps1; the microphone stays closed.
use skyfall_core::{VoiceConfig, VoiceEvent as E};
use skyfall_voice::{News, Order, VoiceEngine, asr::{Tiny, read_wav}};
use std::{path::Path, sync::{Arc, atomic::{AtomicUsize, Ordering::SeqCst}, mpsc::{Receiver, channel}}, time::Duration};

fn root() -> &'static Path { Path::new(env!("CARGO_MANIFEST_DIR")) }

fn engine() -> Option<(VoiceEngine, Receiver<E>)> {
    let models = root().join("../../models");
    if !models.join("speech/tokens.txt").is_file() { eprintln!("SKIPPED: run scripts/get-models.ps1 first"); return None }
    // The voice profile of whoever uses this PC would turn the recordings away.
    static ALONE: std::sync::Once = std::sync::Once::new();
    ALONE.call_once(|| unsafe { std::env::set_var("LOCALAPPDATA", std::env::temp_dir().join("skyjet-no-profile")) });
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

    assert!(v.finish_training().is_err(), "nothing was read aloud");
    assert!(!skyfall_voice::input_devices().unwrap().iter().any(|d| d.id.is_empty()));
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

/// Stands in for Gemini: every turn comes back as `words` and a call to open Chrome after `delay`. Returns its address and how
/// many turns it was asked for.
fn pretend_cloud(words: &'static str, delay: Duration) -> (String, Arc<AtomicUsize>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let (url, turns) = (format!("ws://{}/", l.local_addr().unwrap()), Arc::new(AtomicUsize::new(0)));
    let n = turns.clone();
    std::thread::spawn(move || for s in l.incoming() {
        let mut ws = tungstenite::accept(s.unwrap()).unwrap();
        while let Ok(m) = ws.read() {
            let Ok(m) = m.into_text() else { continue };
            if m.contains(r#""setup""#) { let _ = ws.send(r#"{"setupComplete":{}}"#.into()); }
            if !m.contains("activityEnd") { continue }
            n.fetch_add(1, SeqCst);
            std::thread::sleep(delay);
            let _ = ws.send(format!(r#"{{"serverContent":{{"inputTranscription":{{"text":"{words}"}}}}}}"#).into());
            let _ = ws.send(r#"{"toolCall":{"functionCalls":[{"id":"a","name":"act","args":{"actions":[{"action":"open_app","target":"Chrome"}]}}]}}"#.into());
        }
    });
    (url, turns)
}

#[test]
fn the_cloud_replaces_the_words_but_nobody_waits_long_for_it() {
    let Some((v, rx)) = engine() else { return };
    let x = read_wav(&root().join("tests/data/arctic_aup_a0035.wav")).unwrap();
    let quiet = vec![0.0; 24_000];
    let hear = |speakers| { v.feed(&x, speakers, true); v.feed(&quiet, None, true); let e = outcome(&rx); let after = match e.last() { Some(E::Final { since_speech_end_ms, .. }) => *since_speech_end_ms, _ => 0.0 }; (e, after) };
    // Whether a comma is heard depends on how fast this PC is at the moment.
    let text = |e: &[E]| match e.last() { Some(E::Final { text, .. }) => text.replace(',', ""), other => panic!("{other:?}") };
    let (e, alone) = hear(None);
    let local = text(&e);

    let (url, turns) = pretend_cloud("क्रोम खोलो", Duration::from_millis(100));
    v.set_cloud_at(Some("sk-test".into()), &url);
    let (e, _) = hear(None);
    assert!(text(&e).starts_with("क्रोम खोलो"), "{e:?}");
    assert!(matches!(e.last(), Some(E::Final { alternatives, .. }) if alternatives[0] == local), "{e:?}");
    assert!(e.iter().any(|e| matches!(e, E::Partial { .. })), "the local model goes on");
    let wanted: Vec<_> = e.iter().filter_map(|e| match e { E::Request { actions, ask, heard, .. } => Some((actions[0].action.as_str(), actions[0].target.as_str(), ask, heard.as_str())), _ => None }).collect();
    assert!(!wanted.is_empty() && wanted.iter().all(|w| (w.0, w.1, w.2) == ("open_app", "Chrome", &None)), "{e:?}");
    let asked = turns.load(SeqCst);
    let sent = v.cloud_status().seconds_sent;
    assert!(sent > 1.0 && sent < x.len() as f64 / 16e3 + 1.5, "{sent}");

    v.allow_cloud(false);
    assert_eq!(text(&hear(None).0), local);
    v.allow_cloud(true);
    assert_eq!((turns.load(SeqCst), v.cloud_status().seconds_sent), (asked, sent), "nothing goes out while it is forbidden");

    // The loudspeakers are not the user.
    let e = { let echo: Vec<f32> = (0..x.len()).map(|i| i.checked_sub(1280).map_or(0.0, |j| x[j] * 0.3)).collect(); v.feed(&echo, Some(&x), true); v.feed(&quiet, None, true); outcome(&rx) };
    assert!(matches!(e.last(), Some(E::Rejected { reason, .. }) if reason == "playback"), "{e:?}");
    assert_eq!(turns.load(SeqCst), asked);

    let (slow, _) = pretend_cloud("too late", Duration::from_secs(4));
    v.set_cloud_at(Some("sk-test".into()), &slow);
    let (e, after) = hear(None);
    assert_eq!(text(&e), local);
    // The reading itself takes longer on a slow PC; the answer would come 4 seconds later.
    assert!(after < alone + 2_500.0, "{after} ms against {alone} ms alone: it waited for the answer");
    eprintln!("ended after {after} ms, alone {alone} ms");
    std::thread::sleep(Duration::from_secs(4));
    assert!(!rx.try_iter().any(|e| matches!(e, E::Final { .. } | E::Request { .. })), "the late answer is dropped");

    // A listener of the app instead, which only gives words.
    let (orders, inbox) = channel();
    v.set_ear(Some(Box::new(move |o| { let _ = orders.send(o); })));
    v.set_cloud(None, "hi");
    let voice = &v;
    std::thread::scope(|s| {
        s.spawn(move || while let Ok(o) = inbox.recv_timeout(Duration::from_secs(20)) { if let Order::Ask(u) = o { voice.ear_heard(u, News::Said("Chrome kholo".into())); break } });
        let (e, _) = hear(None);
        assert_eq!(text(&e), "Chrome kholo");
        assert!(!e.iter().any(|e| matches!(e, E::Request { .. })), "{e:?}");
    });
    v.set_ear(None);
    assert_eq!(text(&hear(None).0), local);
}

/// The library has code of its own for every kind of processor, and all must hear the same.
#[test]
fn the_second_model_hears_the_same_everywhere() {
    let files = ["hindi.tzf", "second_vad.onnx"].map(|f| root().join("../../models").join(f));
    if !files.iter().all(|f| f.is_file()) { eprintln!("SKIPPED: run scripts/get-models.ps1 first"); return }
    let x = read_wav(&root().join("tests/data/arctic_aup_a0035.wav")).unwrap();
    let t = std::time::Instant::now();
    let words = Tiny::load(&files, "en", 4).unwrap().decode(&x, &|| true).unwrap();
    eprintln!("{words:?} after {} ms for {} ms of speech", t.elapsed().as_millis(), x.len() / 16);
    assert_eq!(words, "He stopped and Philip noded at the horrified question in his eyes.");
}

#[test]
fn missing_models_are_an_error_at_start() {
    let cfg = VoiceConfig { model_dir: "Z:/nowhere".into(), ..Default::default() };
    assert!(VoiceEngine::start(cfg, |_| ()).err().unwrap().to_string().contains("get-models"));
}

/// Opens the real microphone. Nothing is stored. Run with `--ignored`.
#[test]
#[ignore = "uses the real microphone"]
fn live_devices() {
    let Some((v, rx)) = engine() else { return };
    let count = |ms: u64| { std::thread::sleep(Duration::from_millis(ms)); rx.try_iter().inspect(|e| if !matches!(e, E::Level { .. }) { println!("{e:?}") }).filter(|e| matches!(e, E::Level { .. })).count() };
    println!("{:?}", skyfall_voice::input_devices().unwrap().iter().map(|d| &d.name).collect::<Vec<_>>());
    v.set_listening(true);
    assert!(count(2000) > 30, "no sound arrived");
    v.set_listening(false);
    count(500);
    assert_eq!(count(1000), 0, "sound still arrives after listening was switched off");
}

const fn shareable<T: Send + Sync>() {}
const _: () = shareable::<VoiceEngine>();
