use crate::{asr::{self, Hypothesis, Offline, Stream, Streaming, Word, read}, audio, cloud::{self, Cloud, CloudStatus, News, Order}, echo::{self, rms}, speaker::{self, Speaker}, snap::Snaps, turn::{Near, canonical, is_noise, only_stop, real_words, words, Edge, Scene, Turn, VAD_HANGOVER_MS}};
use anyhow::{Context, Result, bail};
use sherpa_onnx::{SileroVadModelConfig, VadModelConfig, VoiceActivityDetector};
use skyfall_core::{VoiceConfig, VoiceEvent};
use std::{collections::VecDeque, path::{Path, PathBuf}, sync::{Arc, Mutex, OnceLock, RwLock, atomic::{AtomicBool, AtomicU64, Ordering::SeqCst}, mpsc}, thread::{self, JoinHandle}, time::{Duration, Instant}};
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};

/// Silero's window: 32 ms.
const FRAME: usize = 512;
const FRAME_MS: u64 = 32;
/// Audio kept from before the detector opened, so the first syllable is not clipped.
const PRE_ROLL: usize = 16 * 300;
/// The detector stays shut on faint or muffled speech, so it alone hears such sound raised to this loudness. Raising
/// louder sound too made it miss speech in noise. The recogniser does not care about loudness.
const AUDIBLE: f32 = 0.06;
const MOST_GAIN: f32 = 10.0;
/// -44 dBFS. Fainter sound stays as it is: muffled speech near the microphone peaks above this, talk across the room below.
const FAINT_VOICE: f32 = 0.006;
/// Per frame, so that the gain returns within a second or two after something loud.
const LOUDNESS_FADES: f32 = 0.98;
/// The detector needs this much speech before it opens. It counts whole frames, so this is two of them; 50 would be three.
const VAD_ONSET_MS: u64 = 30;

/// Speech after the detector opened before the first decode, and between decodes.
const FIRST_LOOK: usize = 16 * 64;
const LOOK_EVERY: usize = 16 * 64;
/// While a task runs and it is not certain yet that the user is talking to it, every look counts, for it may find a "stop". So
/// it waits until no newer sound than this is there. On a slow PC a look takes 300 ms, and the next one would begin with old sound.
/// Silence added at the end made "stop" readable 50 ms sooner, but other sentences often came out empty.
const NEWEST: Duration = Duration::from_millis(50);
/// But never longer than for this much sound, should a PC not keep up at all.
const LATEST: usize = 16 * 300;
/// So far behind the microphone, old sound is not read on the way: one reading once it has caught up has all of it.
const BEHIND: Duration = Duration::from_millis(1000);
/// Below this share of the loudest frame (-28 dB) the voice has probably stopped, which shows 60 ms or more before the
/// detector says so. A look started then counts for the pause, unless the sound comes back or stays faint for `FAINT` frames.
const HUSH: f32 = 0.04;
const FAINT: usize = 8;
/// This far into a pause a closed sentence gets the second look that lets it end early.
const CONFIRM_MS: u64 = 260;
/// Frames of quiet (160 ms) after which the runtime may act on words that could still go on ("open YouTube" + "Music").
/// Longer than the gaps inside and between words of fluent speech.
const PAUSE: usize = 5;
/// A pause after this much audio settles the words so far, for the Final too.
const SETTLE: usize = 16 * 5_000;
/// Up to this length a drop in loudness is worth a reading of the whole utterance, which then becomes the Final.
const SHORT: usize = 16 * 3_000;
/// Once this much audio is undecided, words that two looks agree on are fixed and live looks no longer decode them, so
/// that a look costs the same however long the sentence is. The Final still reads everything since the last long pause,
/// because a reading that begins in mid-sentence sometimes loses words. The newest `YOUNG` part always stays open.
const WINDOW: usize = 16 * 1_600;
const YOUNG: usize = 16 * 800;
/// Audio before the open words that is decoded with them, only for context.
const CONTEXT: usize = 16 * 800;
/// Word times jitter by one step of the model (80 ms), so the border needs a gap of three and allows for one and a half.
const GAP: usize = 16 * 240;
const JITTER: usize = 16 * 120;

/// Below this a Final is uncertain: with the secondary model on, exactly one more Final with `secondary: true` follows
/// for the same utterance, unless the user speaks again first.
pub const UNCERTAIN: f32 = 0.80;
/// Two looks below this, and the second model starts to listen while the user is still talking.
const DOUBT: f32 = 0.6;
/// A turn that never got louder than this (-38 dBFS) is hardly meant for us, so it does not load the second model.
const WORTH_LOADING: f32 = 0.012;
/// Frames of voice (0.8 s) that are worth a second opinion although no words came out.
const HINDI: usize = 25;
/// Cosine similarity needed to count as the enrolled speaker, who alone may command when the user wants that.
const SAME_SPEAKER: f32 = 0.45;
/// Below this it is clearly someone else. With a voice profile that is enough to ignore a voice, also without that wish.
const SOMEONE_ELSE: f32 = 0.25;
/// The newest part of an utterance, which is all this milder check looks at.
const VOICE_SAMPLE: usize = 16 * 3_000;
/// Frames of voice (0.8 s) that tell people apart. After less, a finished turn is not refused for its voice.
const VOICE_KNOWN: usize = 25;
/// With a voice profile the newest speech (1.5 s) is checked after every so many frames of voice (0.4 s). Two checks in a row
/// that hear someone else, and that voice neither opens a turn nor keeps one open. Less speech, or a higher limit, shut out
/// the right voice at times; televisions and music are below this limit in 80 to 100 % of checks.
const OTHER_VOICE: f32 = 0.20;
const VOICE_RECENT: usize = 16 * 1_500;
const VOICE_EVERY: usize = 12;
/// Sound this much louder (3 dB) than the other voice is heard at once, before a check can tell whose it is.
const LOUDER: f32 = 1.4;
/// Loudness correlation above which the microphone is hearing our own speakers.
const PLAYBACK: f32 = 0.80;
/// After this long without any voice the other one is forgotten.
const ALONE_MS: u64 = 5_000;
/// Sound on both sides of the moment at which the voices changed.
const SWITCH: usize = 16 * 300;

/// More made decoding no faster on a laptop with four fast cores.
const THREADS: i32 = 2;
/// The second model listens along in pieces of this size.
const PIECE: usize = 16 * 250;
/// It takes 0.7 GB, so it is loaded when the first model is in doubt and dropped after this long without use.
const KEEP: Duration = Duration::from_secs(300);
/// Not listening for this long, the speech model (0.7 GB) need not stay in memory. Windows gets it back and reads it from the disk
/// only if it needed the room meanwhile. Loading it anew would take 3 s, and using it straight from its file made decoding slower.
const REST: Duration = Duration::from_secs(60);
/// Past this long after the first Final its words stand: the model may still be loading, and the runtime waits 4 s.
const LATE: Duration = Duration::from_millis(3_200);

/// After the end of a turn the local words are used if the cloud has not answered by then.
const CLOUD_WAIT: Duration = Duration::from_millis(1_200);
/// The service gives none of its own.
const CLOUD_CONFIDENCE: f32 = 0.95;
/// Audio goes to the cloud in pieces of this size.
const CLOUD_PIECE: usize = 16 * 100;
/// Frames of quiet (a quarter second) after which the cloud is asked what is wanted. Someone who only paused is asked about once
/// more, at the end of the turn: every question costs, and people who talk to each other pause all the time.
const CLOUD_PAUSE: usize = 8;
/// After this many answers in a row that nothing is wanted, people are talking to each other: only the end of a turn is asked about.
const CLOUD_TALK: usize = 2;

type Emit = Arc<dyn Fn(VoiceEvent) + Send + Sync>;

#[derive(Clone, Copy, PartialEq)]
enum Source { Microphone, Speakers, Fed }

enum Msg {
    Audio(Source, Vec<f32>, Instant),
    Listening(bool),
    Busy(bool),
    Vocabulary(Vec<String>),
    Release,
    Configure(VoiceConfig),
    Cloud(u64, News),
    /// Voice training begins, or ends without a profile.
    Train(bool),
    /// What is being said, or was said last, is a line of the training.
    KeepLine,
    Trained(mpsc::Sender<Result<Vec<f32>>>),
    Quit,
}

enum Second {
    Model(Option<PathBuf>),
    /// More of an utterance that the first model is unsure about, while it is still being spoken.
    Hear { utterance: u64, pcm: Vec<f32> },
    /// The part of it that was not sent yet, and now the answer is wanted.
    Decode { utterance: u64, pcm: Vec<f32>, /** Too short or too faint to load the model for. */ slight: bool, first: Option<Hypothesis>, voice_end: Instant, asked: Instant },
}

struct Shared {
    config: RwLock<VoiceConfig>,
    profile: RwLock<Option<Vec<f32>>>,
    listening: AtomicBool,
    /// Notice two claps while not listening.
    snap: AtomicBool,
    quit: AtomicBool,
    /// Bumped to make the capture threads reopen their device.
    device: AtomicU64,
    /// Not a message: it must overtake the audio that queued up during the decode it answers.
    hint: Mutex<Option<bool>>,
    /// Newest utterance; an older secondary decode is stale.
    utterance: AtomicU64,
}

pub struct VoiceEngine { shared: Arc<Shared>, cloud: Cloud, pipeline: mpsc::Sender<Msg>, captures: Vec<JoinHandle<()>>, worker: Option<JoinHandle<()>> }

impl VoiceEngine {
    /// Returns at once; `Ready` follows when the models are loaded. The microphone stays closed until `set_listening(true)`, unless `snap` is on.
    /// `on_event` is called from several internal threads.
    pub fn start(cfg: VoiceConfig, on_event: impl Fn(VoiceEvent) + Send + Sync + 'static) -> Result<VoiceEngine> {
        let dir = PathBuf::from(&cfg.model_dir);
        for f in ["silero_vad.onnx", "speaker.onnx", "speech/tokens.txt"] {
            if !dir.join(f).is_file() { bail!("{f} is missing from {}; run scripts/get-models.ps1", dir.display()) }
        }
        let emit: Emit = Arc::new(on_event);
        let shared = Arc::new(Shared { snap: cfg.snap.into(), config: RwLock::new(cfg), profile: RwLock::new(speaker::load_profile()), listening: false.into(), quit: false.into(), device: 0.into(), hint: Mutex::default(), utterance: 0.into() });
        let (pipeline, inbox) = mpsc::channel();
        let (answers, em) = (pipeline.clone(), emit.clone());
        let cloud = Cloud::start(move |u, news| { let _ = answers.send(Msg::Cloud(u, news)); }, move |message| em(VoiceEvent::Error { message }))?;
        let mut captures = Vec::new();
        for source in [Source::Microphone, Source::Speakers] {
            let (shared, emit, tx) = (shared.clone(), emit.clone(), pipeline.clone());
            captures.push(thread::Builder::new().name("voice-capture".into()).spawn(move || supervise(source, &shared, &emit, &tx))?);
        }
        let (sh, cl) = (shared.clone(), cloud.clone());
        let worker = thread::Builder::new().name("voice-pipeline".into()).spawn(move || {
            match Pipeline::new(sh, emit.clone(), cl) {
                Ok(mut p) => { emit(VoiceEvent::Ready); p.run(&inbox) }
                Err(e) => emit(VoiceEvent::Error { message: format!("voice could not start: {e:#}") }),
            }
        })?;
        Ok(Self { shared, cloud, pipeline, captures, worker: Some(worker) })
    }

    fn send(&self, m: Msg) { let _ = self.pipeline.send(m); }

    pub fn set_listening(&self, on: bool) {
        self.shared.listening.store(on, SeqCst);
        self.send(Msg::Listening(on));
        self.captures.iter().for_each(|c| c.thread().unpark());
    }
    pub fn set_busy(&self, on: bool) { self.send(Msg::Busy(on)) }
    /// Names and words to favour while recognising.
    pub fn set_vocabulary(&self, words: Vec<String>) { self.send(Msg::Vocabulary(words)) }
    /// Whether the last Partial is a complete command. Forgotten when the words change.
    pub fn set_endpoint_hint(&self, complete: bool) { *self.shared.hint.lock().unwrap() = Some(complete) }
    /// Push-to-talk was released: finish the current utterance now.
    pub fn end_utterance(&self) { self.send(Msg::Release) }
    pub fn configure(&self, cfg: VoiceConfig) {
        self.shared.snap.store(cfg.snap, SeqCst);
        self.send(Msg::Configure(cfg));
        self.captures.iter().for_each(|c| c.thread().unpark());
    }
    /// With a key Gemini Live hears each utterance too: a `Request` says what it wants, and its words become the Final if they
    /// come in time. `None`: only this PC.
    pub fn set_cloud(&self, key: Option<String>, language: &str) { self.cloud.speaks(language); self.set_cloud_at(key, cloud::URL) }
    #[doc(hidden)]
    pub fn set_cloud_at(&self, key: Option<String>, url: &str) { self.cloud.send(Order::Key(key, url.into())) }
    /// Another listener instead of Gemini. It gets the same orders and answers through `ear_heard`.
    pub fn set_ear(&self, ear: Option<cloud::Ear>) { self.cloud.set_ear(ear) }
    /// There is one, and it may listen.
    pub fn has_ear(&self) -> bool { self.cloud.has_ear() }
    pub fn ear_heard(&self, utterance: u64, news: News) { self.send(Msg::Cloud(utterance, news)) }
    /// Forbids sending for now, also for an utterance that is already on its way.
    pub fn allow_cloud(&self, allowed: bool) { self.cloud.allow(allowed) }
    pub fn cloud_status(&self) -> CloudStatus { self.cloud.status() }

    /// While training, anybody is heard and nothing goes to the cloud. The caller says with `keep_line` which utterances count.
    pub fn train(&self, on: bool) { self.send(Msg::Train(on)) }
    pub fn keep_line(&self) { self.send(Msg::KeepLine) }
    /// Ends the training. Stores only the embedding of the voice in the kept lines.
    pub fn finish_training(&self) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.send(Msg::Trained(tx));
        let e = rx.recv_timeout(Duration::from_secs(30)).context("the voice could not be analysed")??;
        speaker::save_profile(&e)?;
        *self.shared.profile.write().unwrap() = Some(e);
        Ok(())
    }
    pub fn delete_speaker(&self) -> Result<()> {
        speaker::delete_profile()?;
        *self.shared.profile.write().unwrap() = None;
        Ok(())
    }
    #[doc(hidden)]
    pub fn set_speaker(&self, voice: Option<Vec<f32>>) { *self.shared.profile.write().unwrap() = voice }
    pub fn speaker_enrolled(&self) -> bool { self.shared.profile.read().unwrap().is_some() }
    /// True only while every Final has been matched against the enrolled voice.
    pub fn verifies_speaker(&self) -> bool { self.shared.config.read().unwrap().verify_speaker && self.speaker_enrolled() }

    /// Tests and benchmarks: sends 16 kHz mono audio through the same pipeline as the microphone. `speakers` is what the
    /// loudspeakers play at the same time. Blocks while feeding; `realtime` paces it like a real microphone.
    pub fn feed(&self, pcm: &[f32], speakers: Option<&[f32]>, realtime: bool) {
        let start = Instant::now();
        for (i, c) in pcm.chunks(160).enumerate() {
            let mut at = Instant::now();
            if realtime {
                at = start + Duration::from_millis(10 * (i as u64 + 1));
                thread::sleep(at.saturating_duration_since(Instant::now()));
            }
            if let Some(s) = speakers.and_then(|s| s.get(i * 160..((i + 1) * 160).min(s.len()))) { self.send(Msg::Audio(Source::Speakers, s.to_vec(), at)) }
            self.send(Msg::Audio(Source::Fed, c.to_vec(), at));
        }
    }
}

impl Drop for VoiceEngine {
    fn drop(&mut self) {
        self.shared.quit.store(true, SeqCst);
        self.send(Msg::Quit);
        self.captures.iter().for_each(|c| c.thread().unpark());
        let me = thread::current().id();
        for t in self.captures.drain(..).chain(self.worker.take()) { if t.thread().id() != me { let _ = t.join(); } }
    }
}

/// Keeps one capture stream open while listening, and reopens it after the device changes or fails.
fn supervise(source: Source, shared: &Shared, emit: &Emit, tx: &mpsc::Sender<Msg>) {
    // `lost`: the chosen microphone is not there, so the usual one is used until listening begins anew.
    let (mut failing, mut lost) = (false, None);
    while !shared.quit.load(SeqCst) {
        let speakers = source == Source::Speakers;
        let wanted = || shared.listening.load(SeqCst) || (!speakers && shared.snap.load(SeqCst));
        if !wanted() { (failing, lost) = (false, None); thread::park(); continue }
        let epoch = shared.device.load(SeqCst);
        let device = if speakers || lost == Some(epoch) { None } else { shared.config.read().unwrap().input_device.clone() };
        let keep = || wanted() && !shared.quit.load(SeqCst) && shared.device.load(SeqCst) == epoch;
        // The audio library panics on some lost devices, which would end this thread for good.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| audio::capture(device.as_deref(), speakers, keep, |pcm| { failing = false; let _ = tx.send(Msg::Audio(source, pcm, Instant::now())); })))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("the audio device went away")));
        if let Err(e) = result {
            if !failing { tracing::warn!(speakers, "capture stopped: {e:#}") }
            if device.is_some() {
                lost = Some(epoch);
                emit(VoiceEvent::Error { message: "the chosen microphone is not connected, so the usual one of Windows is used".into() });
                continue;
            }
            // Without loopback only the playback comparison is lost, so that failure stays in the log.
            if !failing && !speakers { emit(VoiceEvent::Error { message: format!("microphone: {e:#}") }) }
            failing = true;
            thread::park_timeout(Duration::from_millis(500));
        }
    }
}

/// The words of the utterance that live looks do not decode again, and the sample at which the open ones begin. The first
/// `settled.0` words, up to sample `settled.1`, are not decoded again by anyone.
#[derive(Default)]
struct Fixed { words: Vec<Word>, open: usize, settled: (usize, usize) }

impl Fixed {
    /// A long pause: everything up to here is decided.
    fn settle(&mut self, all: &[Word], end: usize) { *self = Self { words: all.to_vec(), open: end, settled: (all.len(), end) } }
    /// Takes the fixed words from a reading of the whole utterance.
    fn correct(&mut self, all: &[Word]) {
        let n = all.iter().skip(self.settled.0).take_while(|w| w.start + JITTER < self.open).count();
        self.words = all[..self.settled.0 + n].to_vec();
    }
    /// `now` and `before` are the last two readings, `end` the length of the audio.
    fn grow(&mut self, now: &[Word], before: &[Word], end: usize) {
        if end - self.open < WINDOW { return }
        let agreed = now.iter().zip(before).take_while(|(a, b)| words(&a.text) == words(&b.text)).count();
        let Some(i) = (self.words.len() + 1..now.len().min(agreed + 1)).rev().find(|i| now[*i].start + YOUNG <= end && now[*i].start >= now[*i - 1].start + GAP) else { return };
        self.words = now[..i].to_vec();
        self.open = now[i].start;
        // A full stop that the sentence went on after was a guess at the edge of the audio.
        for (w, next) in self.words.iter_mut().zip(&now[1..]) {
            if next.text.starts_with(char::is_lowercase) { w.text.truncate(w.text.trim_end_matches(['.', '?', '!']).len()) }
        }
    }
}

/// Whose voice the newest speech is, once there is a profile.
#[derive(Default)]
struct Ear {
    speech: VecDeque<f32>, /** Frames of voice since the last check, and frames without any. */ due: usize, quiet: usize,
    /// Checks in a row that heard someone else, and how loud that one is.
    strange: usize, loud: f32,
    /// Length of the turn when a check last heard the user in it, and how many did. One alone is chance.
    ours: Option<usize>, same: usize,
}
/// Where between `from` and `to` the sound fell for good: the best border between the user and somebody further away.
fn took_over(heard: &[f32], from: usize, to: usize) -> usize {
    let level: Vec<f32> = heard[from..].windows(SWITCH).step_by(FRAME).map(rms).collect();
    let step = SWITCH / FRAME;
    let fall = |i: &usize| level[*i] / level[i + step..].iter().copied().fold(1e-4, f32::max);
    (0..level.len().saturating_sub(step).min((to - from) / FRAME)).max_by(|a, b| fall(a).total_cmp(&fall(b))).map_or(to, |i| from + i * FRAME + SWITCH)
}
impl Ear {
    fn shut(&self) -> bool { self.strange > 1 }
    /// Too little was said to refuse it for its voice, unless the checks have just heard someone else.
    fn unknown(&self, voiced: usize) -> bool { voiced < VOICE_KNOWN && !self.shut() }
}

/// Voice training: the kept lines, and what was said last.
#[derive(Default)]
struct Training { lines: Vec<Vec<f32>>, last: Vec<f32> }

/// A turn that is over, without its words yet.
struct Waiting { utterance: u64, until: Instant, voice_end: Instant, first: Option<Hypothesis>, heard: Vec<f32>, slight: bool, guarded: bool, interrupted: bool }

struct Pipeline {
    shared: Arc<Shared>, emit: Emit, cloud: Cloud,
    /// Samples of `heard` that went to the cloud, and whether it may have them (the voice was checked).
    clouded: usize, ours: bool,
    /// It was asked about all of them, it owes the answer, and its words so far.
    asked: bool, owed: bool, words: Option<String>, /** It said that something is wanted. */ wanted: bool, /** No question before the end of the turn any more. */ hold: bool, /** Answers in a row that nothing is wanted. */ ignored: usize, waiting: Option<Waiting>, second: mpsc::Sender<Second>,
    vad: VoiceActivityDetector, model: Offline,
    /// Loaded when a voice has to be checked or learned, which most people never ask for.
    speaker: OnceLock<Speaker>,
    hotwords: String, vocabulary: Vec<String>, busy: bool,
    pending: Vec<f32>, clock: u64, floor: f32, /** Recent loudness, for the detector's gain. */ loud: f32, recent: VecDeque<f32>,
    speakers: VecDeque<echo::Level>, speakers_pending: Vec<f32>, mic: Vec<echo::Level>,
    turn: Turn, heard: Vec<f32>, fixed: Fixed, reading: Vec<Word>,
    /// Decode of everything said, valid until the voice returns.
    seen: Option<Hypothesis>,
    /// Newest decode that was clearly speech. The model sometimes returns nothing for one particular length of a clip.
    good: Option<Hypothesis>, /** Length of the turn then. */ good_at: usize, confirmed: bool, next_look: usize,
    /// The first model is unsure, so the second one listens along; `sent` samples of `heard` have gone to it.
    doubt: bool, unsure: usize, sent: usize,
    /// Loudest frame of the turn, and frames since the sound last rose above the hush.
    peak: f32, hush: usize,
    /// At the last look the microphone was following the speakers.
    playback: bool, voiced: usize, voice: bool, near: Near, ear: Ear, training: Option<Training>,
}

fn load(dir: &Path) -> Result<(VoiceActivityDetector, Offline)> {
    let vad = VoiceActivityDetector::create(&VadModelConfig {
        silero_vad: SileroVadModelConfig { model: Some(dir.join("silero_vad.onnx").to_string_lossy().into_owned()), threshold: 0.5, min_silence_duration: VAD_HANGOVER_MS as f32 / 1e3,
            min_speech_duration: VAD_ONSET_MS as f32 / 1e3, window_size: FRAME as i32, max_speech_duration: 60.0 },
        sample_rate: asr::RATE, num_threads: 1, provider: Some("cpu".into()), ..Default::default()
    }, 65.0).context("could not load the voice detector")?;
    let model = Offline::load(&dir.join("speech"), THREADS, "", true)?;
    // The first decode allocates and is slow; the user should not be the one to pay for it.
    model.decode(&[0.0; asr::RATE as usize], "");
    Ok((vad, model))
}

fn second_model(cfg: &VoiceConfig) -> Second { Second::Model(cfg.secondary_enabled.then(|| Path::new(&cfg.model_dir).join("hinglish"))) }

impl Pipeline {
    fn new(shared: Arc<Shared>, emit: Emit, cloud: Cloud) -> Result<Self> {
        let cfg = shared.config.read().unwrap().clone();
        let (vad, model) = load(Path::new(&cfg.model_dir))?;
        let (second, jobs) = mpsc::channel();
        let (sh, em) = (shared.clone(), emit.clone());
        thread::Builder::new().name("voice-second".into()).spawn(move || second_opinion(&sh, &em, &jobs))?;
        let _ = second.send(second_model(&cfg));
        let me = Self { shared, emit, cloud, clouded: 0, ours: false, asked: false, owed: false, words: None, wanted: false, hold: false, ignored: 0, waiting: None, second, vad, model, speaker: OnceLock::new(), hotwords: String::new(), vocabulary: vec![], busy: false, pending: vec![], clock: 0, floor: 0.002, loud: 0.0,
            recent: VecDeque::new(), speakers: VecDeque::new(), speakers_pending: vec![], mic: vec![], turn: Turn::default(), heard: vec![], fixed: Fixed::default(), reading: vec![], seen: None, good: None, good_at: 0, confirmed: false, next_look: 0, doubt: false, unsure: 0, sent: 0, peak: 0.0, hush: 0, playback: false, voiced: 0, voice: false, near: Near::default(), ear: Ear::default(), training: None };
        // Needed at once: a broken file should show now, not as commands that nobody accepts.
        if cfg.verify_speaker && me.shared.profile.read().unwrap().is_some() { let _ = me.speaker.set(Speaker::load(&Path::new(&cfg.model_dir).join("speaker.onnx"))?); }
        Ok(me)
    }

    fn run(&mut self, inbox: &mpsc::Receiver<Msg>) {
        // `rest`: when the memory is given back. None while listening, and once it has been.
        let (mut listening, mut snaps, mut rest) = (false, Snaps::default(), Some(Instant::now() + REST));
        loop {
            let m = match self.waiting.as_ref().map(|w| w.until).or(rest) {
                None => inbox.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
                Some(until) => inbox.recv_timeout(until.saturating_duration_since(Instant::now())),
            };
            if rest.is_some_and(|r| Instant::now() >= r) {
                rest = None;
                if let Err(e) = unsafe { K32EmptyWorkingSet(GetCurrentProcess()) }.ok() { tracing::warn!("memory was not given back: {e}") }
            }
            // Audio keeps coming, so the time is checked here too.
            if self.waiting.as_ref().is_some_and(|w| Instant::now() >= w.until) && !matches!(m, Ok(Msg::Cloud(..))) { self.settle() }
            let m = match m { Ok(m) => m, Err(mpsc::RecvTimeoutError::Timeout) => continue, Err(_) => return };
            match m {
                Msg::Cloud(u, news) => self.news(u, news),
                Msg::Audio(Source::Speakers, pcm, at) => self.speakers(&pcm, at),
                // Not listening: no words are looked for, also not in leftovers from before the microphone was switched off.
                Msg::Audio(Source::Microphone, pcm, _) if !listening => if self.shared.snap.load(SeqCst) && snaps.hear(&pcm) { (self.emit)(VoiceEvent::Snap) },
                Msg::Audio(_, pcm, at) => self.audio(&pcm, at),
                Msg::Listening(on) => {
                    // Brings the model back before the first words need it.
                    if on && !listening && rest.is_none() { self.model.decode(&[0.0; asr::RATE as usize], ""); }
                    if on || listening { rest = (!on).then(|| Instant::now() + REST) }
                    listening = on; snaps = Snaps::default(); if on { self.turn.listen() } else { self.silence() }
                }
                Msg::Busy(on) => self.busy = on,
                Msg::Release => self.turn.release(self.clock, self.voice),
                Msg::Vocabulary(v) => { self.hotwords = self.model.hotwords(&v); self.vocabulary = v }
                Msg::Configure(cfg) => self.configure(cfg),
                Msg::Train(on) => { self.drop_turn("learning the voice"); self.training = on.then(Training::default) }
                Msg::KeepLine => if let Some(t) = &mut self.training {
                    let line = if self.turn.active() { self.heard.clone() } else { std::mem::take(&mut t.last) };
                    if !line.is_empty() { t.lines.push(line) }
                }
                Msg::Trained(reply) => {
                    let lines = self.training.take().unwrap_or_default().lines;
                    let voices: Vec<_> = lines.iter().filter_map(|l| self.embed(l)).collect();
                    let _ = reply.send(speaker::average(&voices, SAME_SPEAKER).context("too few lines were read, or they did not sound like one voice. Try again in a quiet place"));
                }
                Msg::Quit => return,
            }
        }
    }

    fn configure(&mut self, cfg: VoiceConfig) {
        let old = self.shared.config.read().unwrap().clone();
        if cfg.model_dir != old.model_dir {
            match load(Path::new(&cfg.model_dir)) {
                Ok((vad, model)) => {
                    self.drop_turn("the speech model changed");
                    (self.vad, self.model, self.speaker) = (vad, model, OnceLock::new());
                    self.hotwords = self.model.hotwords(&self.vocabulary);
                }
                Err(e) => return (self.emit)(VoiceEvent::Error { message: format!("kept the old voice settings: {e:#}") }),
            }
        }
        if (cfg.secondary_enabled, &cfg.model_dir) != (old.secondary_enabled, &old.model_dir) { let _ = self.second.send(second_model(&cfg)); }
        let moved = cfg.input_device != old.input_device;
        *self.shared.config.write().unwrap() = cfg;
        if moved { self.shared.device.fetch_add(1, SeqCst); }
    }

    fn speakers(&mut self, pcm: &[f32], at: Instant) {
        self.speakers_pending.extend_from_slice(pcm);
        let mut rest = self.speakers_pending.len();
        for f in self.speakers_pending.as_chunks::<FRAME>().0 {
            rest -= FRAME;
            self.speakers.push_back((at - Duration::from_secs_f64(rest as f64 / 16e3), rms(f)));
        }
        self.speakers_pending.drain(..self.speakers_pending.len() - rest);
        while self.speakers.len() > 1000 { self.speakers.pop_front(); }
    }

    fn audio(&mut self, pcm: &[f32], at: Instant) {
        self.pending.extend_from_slice(pcm);
        while self.pending.len() >= FRAME {
            let f: Vec<f32> = self.pending.drain(..FRAME).collect();
            self.frame(&f, at - Duration::from_secs_f64(self.pending.len() as f64 / 16e3));
        }
    }

    fn frame(&mut self, f: &[f32], at: Instant) {
        self.clock += FRAME_MS;
        let level = rms(f);
        // -60 dB to -10 dB fills the waveform.
        (self.emit)(VoiceEvent::Level { rms: ((level.max(1e-6).log10() * 20.0 + 60.0) / 50.0).clamp(0.0, 1.0) });
        self.loud = level.max(self.loud * LOUDNESS_FADES);
        let gain = if self.loud < FAINT_VOICE { 1.0 } else { (AUDIBLE / self.loud).clamp(1.0, MOST_GAIN) };
        self.vad.accept_waveform(&f.iter().map(|v| (v * gain).clamp(-1.0, 1.0)).collect::<Vec<_>>());
        while !self.vad.is_empty() { self.vad.pop() }
        let voice = self.vad.detected();
        if !voice { self.floor += (level - self.floor) * if level < self.floor { 0.3 } else { 0.03 } }
        self.recent.extend(f);
        while self.recent.len() > VOICE_RECENT { self.recent.pop_front(); }
        self.mic.push((at, level));

        let sensitivity = self.shared.config.read().unwrap().sensitivity;
        // A new turn must stand out from the room: 9 dB at the lowest sensitivity, nothing extra at the highest.
        let loudest = self.mic.iter().rev().take(6).map(|l| l.1).fold(0.0, f32::max);
        let voice = voice && (self.turn.active() || loudest > self.floor * 10f32.powf(0.45 * (1.0 - sensitivity)));
        let voice = self.near.hears(self.clock, level, voice, self.turn.active());
        let shut = self.ear.shut();
        let voice = self.known(f, level, voice);
        // The check that recognised the user needed some of their words.
        let missed = if shut && !self.ear.speech.is_empty() { VOICE_RECENT } else { PRE_ROLL };
        if let Some(complete) = self.shared.hint.lock().unwrap().take() { self.turn.hint(complete) }
        let edge = self.turn.frame(self.clock, voice);
        match edge {
            Some(Edge::Start) => {
                self.settle();
                let u = self.shared.utterance.fetch_add(1, SeqCst) + 1;
                (self.emit)(VoiceEvent::SpeechStart { utterance: u });
                self.heard = self.recent.iter().skip(self.recent.len().saturating_sub(missed)).copied().collect();
                (self.ear.ours, self.ear.same) = ((missed > PRE_ROLL).then_some(self.heard.len()), 0);
                self.playback = echo::follows(&self.mic, &self.speakers) > PLAYBACK;
                (self.clouded, self.ours) = (0, self.shared.profile.read().unwrap().is_none());
                (self.asked, self.owed, self.words, self.wanted, self.hold) = (false, false, None, false, self.ignored >= CLOUD_TALK);
                self.mic.drain(..self.mic.len().saturating_sub(PRE_ROLL / FRAME));
                (self.fixed, self.reading) = (Fixed::default(), vec![]);
                (self.seen, self.good) = (None, None);
                (self.doubt, self.unsure, self.sent) = (false, 0, 0);
                (self.voiced, self.peak, self.hush) = (0, loudest, 0);
                self.next_look = self.heard.len() + if self.eager() { 0 } else { FIRST_LOOK };
            }
            Some(Edge::End) => { self.heard.extend_from_slice(f); self.finish(at) }
            None if self.turn.active() => {
                self.heard.extend_from_slice(f);
                self.peak = self.peak.max(level);
                self.hush = if level < self.peak * HUSH || !voice { self.hush + 1 } else { 0 };
                if self.hush == PAUSE && let Some(h) = self.seen.clone() && self.sure(&h) { self.tell(h.text, true, at) }
                if voice { self.voiced += 1; self.confirmed = false; if self.hush == 0 { self.seen = None } }
                let paused = self.voice && !voice;
                let short = self.heard.len() - self.fixed.settled.1 < SHORT;
                let over = voice && self.hush == 2 && short || paused && (self.seen.is_none() || self.hush > FAINT);
                let behind = at.elapsed() > BEHIND;
                if !behind && (over || voice && self.hush < 2 && self.heard.len() >= self.next_look && (!self.eager() || at.elapsed() < NEWEST || self.heard.len() >= self.next_look + LATEST)) { self.look(at, over) }
                else if !behind && !voice && !self.confirmed && self.clock - self.turn.last_voice() + VAD_HANGOVER_MS >= CONFIRM_MS && self.turn.may_settle() {
                    self.confirmed = true;
                    if self.hypothesis(&self.decode(true, 0)).text == self.turn.text() { self.turn.settle() }
                }
                // A pause that was not read must not be settled: its last words are not in the reading yet.
                if paused && !behind && self.heard.len() - self.fixed.settled.1 > SETTLE { self.fixed.settle(&self.reading, self.heard.len()) }
            }
            None => { let extra = self.mic.len().saturating_sub(64); self.mic.drain(..extra); }
        }
        if self.doubt && self.turn.active() && self.heard.len() >= self.sent + PIECE {
            let _ = self.second.send(Second::Hear { utterance: self.shared.utterance.load(SeqCst), pcm: self.heard[self.sent..].to_vec() });
            self.sent = self.heard.len();
        }
        if self.turn.active() {
            // Going on after a pause: the silence between is left out.
            if self.asked && voice && self.hush == 0 { self.asked = false; self.clouded = self.clouded.max(self.heard.len().saturating_sub(PRE_ROLL)) }
            if !self.asked { self.share(CLOUD_PIECE); if self.hush >= CLOUD_PAUSE && !self.hold { self.hold = true; self.ask_cloud() } }
        }
        self.voice = voice;
    }

    /// Is this frame of voice worth listening to? Not while somebody else talks, as far as a voice profile can tell.
    fn known(&mut self, f: &[f32], level: f32, voice: bool) -> bool {
        let ear = &mut self.ear;
        if !voice {
            ear.quiet += 1;
            if ear.quiet == PAUSE * 3 { ear.speech.clear() }
            if ear.quiet as u64 * FRAME_MS > ALONE_MS { *ear = Ear::default() }
            return false;
        }
        if self.training.is_some() || self.shared.profile.read().unwrap().is_none() { return true }
        if ear.shut() && level > ear.loud * LOUDER { *ear = Ear::default(); return true }
        ear.quiet = 0;
        ear.loud = ear.loud.max(level);
        ear.due += 1;
        ear.speech.extend(f);
        while ear.speech.len() > VOICE_RECENT { ear.speech.pop_front(); }
        if ear.due < VOICE_EVERY || ear.speech.len() < VOICE_KNOWN * FRAME { return !ear.shut() }
        ear.due = 0;
        let like = self.likeness(&self.ear.speech.iter().copied().collect::<Vec<_>>());
        if like >= OTHER_VOICE {
            self.ear.strange = 0;
            if like >= SOMEONE_ELSE { (self.ear.ours, self.ear.same) = (Some(self.heard.len()), self.ear.same + 1) }
        } else if self.ear.speech.len() == VOICE_RECENT {
            self.ear.strange += 1;
            if self.ear.strange == 1 { self.ear.loud = 0.0 }
            if self.ear.strange == 2 && self.turn.active() { self.leave() }
        }
        !self.ear.shut()
    }
    /// How much this sounds like the user. Certain without a profile, and when there is too little to tell.
    fn likeness(&self, speech: &[f32]) -> f32 {
        let Some(p) = self.shared.profile.read().unwrap().clone() else { return 1.0 };
        self.embed(speech).map_or(1.0, |e| speaker::similarity(&p, &e))
    }
    /// Someone else has taken over. The turn ends, and with it the user's words: where the sound fell for good, in the
    /// last speech that a check still took for theirs.
    fn leave(&mut self) {
        if let Some(ours) = self.ear.ours {
            let cut = took_over(&self.heard, ours.saturating_sub(VOICE_RECENT), ours);
            let late = (self.heard.len() - cut) as u64 / 16;
            self.heard.truncate(cut + CONTEXT / 8);
            self.seen = None;
            if self.good_at > self.heard.len() { self.good = None }
            if self.fixed.settled.1 > self.heard.len() { self.fixed = Fixed::default() }
            // The second model heard the other voice too, so it begins again.
            if self.sent > self.heard.len() { self.sent = 0; let _ = self.second.send(Second::Hear { utterance: 0, pcm: vec![] }); }
            self.turn.over(self.clock - late);
        } else { self.turn.over(self.clock) }
    }

    /// Sends what is new once this is a voice near the microphone, not the speakers and not a stranger.
    fn share(&mut self, least: usize) {
        if !self.cloud.usable() || self.training.is_some() { return }
        let u = self.shared.utterance.load(SeqCst);
        // Hindi often gets no words here, and they are what the voice is otherwise checked with.
        if !self.ours && self.clouded == 0 && self.voiced == VOICE_KNOWN { self.ours = self.is_owner() }
        // Known once, true for the whole utterance: MAX means never. A voice that is not checked yet can still turn out to be ours.
        if self.playback || !self.ours && self.clouded > 0 { self.cloud.send(Order::Drop(u)); self.clouded = usize::MAX }
        if !self.ours { return }
        if self.peak >= WORTH_LOADING && self.heard.len() >= self.clouded.saturating_add(least) {
            self.cloud.send(Order::Audio(u, self.heard[self.clouded..].to_vec()));
            self.clouded = self.heard.len();
        }
    }

    fn ask_cloud(&mut self) {
        self.share(1);
        if self.asked || !(1..usize::MAX).contains(&self.clouded) { return }
        (self.asked, self.owed) = (true, true);
        self.cloud.send(Order::Ask(self.shared.utterance.load(SeqCst)));
    }

    fn news(&mut self, u: u64, news: News) {
        // Too late, or taken back because the sound was not the user.
        if u != self.shared.utterance.load(SeqCst) || !self.turn.active() && self.waiting.is_none() || self.clouded == usize::MAX { return }
        match news {
            News::Heard(w) => { if self.words.as_ref() != Some(&w) { self.turn.heard(self.clock) } return self.words = Some(w) }
            News::Said(w) => self.words = Some(w),
            News::Lost => self.words = None,
            News::Wants(actions, ask) => {
                let (nothing, spoken) = (actions.is_empty() && ask.is_none(), Instant::now());
                let (since, new) = match &mut self.waiting {
                    Some(w) => (ms(w.voice_end.elapsed()), w.guarded && !nothing && !std::mem::replace(&mut w.interrupted, true)),
                    None => ((self.clock - self.turn.last_voice() + VAD_HANGOVER_MS) as f32, self.busy && !nothing && self.turn.interrupt()),
                };
                if new { self.interrupt(spoken) }
                (self.emit)(VoiceEvent::Request { utterance: u, actions, ask, heard: self.words.clone().unwrap_or_default(), since_speech_end_ms: since });
                self.wanted |= !nothing;
                self.ignored = if nothing { self.ignored + 1 } else { 0 };
            }
        }
        self.owed = false;
        if self.waiting.is_some() { self.settle() }
    }

    /// The cloud answered, or it is not waited for any longer.
    fn settle(&mut self) {
        let Some(w) = self.waiting.take() else { return };
        let u = w.utterance;
        // Where the local model heard nothing it may have been a cough, and "yes" could approve something.
        // No answer yet, so its words may be only the first few. Then the whole sentence as heard here is better.
        let short = |t: &String| self.owed && w.first.as_ref().is_some_and(|h| real_words(t).len() < real_words(&h.text).len());
        let text = self.words.take().filter(|t| !short(t)).map(canonical).filter(|t| !real_words(t).is_empty() && (w.first.is_some() || self.wanted || only_stop(t)));
        match (text, w.first) {
            (Some(text), first) => (self.emit)(VoiceEvent::Final { utterance: u, text, confidence: CLOUD_CONFIDENCE, alternatives: first.into_iter().map(|h| h.text).collect(), since_speech_end_ms: ms(w.voice_end.elapsed()), secondary: false }),
            (None, Some(h)) => self.finished(u, h, &w.heard, w.slight, w.voice_end),
            (None, None) if !w.slight && self.shared.config.read().unwrap().secondary_enabled => self.ask(u, None, &w.heard, false, w.voice_end),
            (None, None) => (self.emit)(VoiceEvent::Rejected { utterance: u, reason: "no words".into() }),
        }
    }
    /// The local words count; when they are doubtful the second model is asked.
    fn finished(&self, utterance: u64, h: Hypothesis, heard: &[f32], slight: bool, voice_end: Instant) {
        let uncertain = self.shared.config.read().unwrap().secondary_enabled && h.confidence < UNCERTAIN;
        (self.emit)(VoiceEvent::Final { utterance, text: h.text.clone(), confidence: h.confidence, alternatives: vec![], since_speech_end_ms: ms(voice_end.elapsed()), secondary: false });
        if uncertain { self.ask(utterance, Some(h), heard, slight, voice_end) }
    }
    fn ask(&self, utterance: u64, first: Option<Hypothesis>, heard: &[f32], slight: bool, voice_end: Instant) {
        let _ = self.second.send(Second::Decode { utterance, pcm: heard[self.sent.min(heard.len())..].to_vec(), slight, first, voice_end, asked: Instant::now() });
    }

    /// Decodes what was said so far and reports new words. `over`: the voice seems to have stopped, so this may become the Final. The next look waits longer than this one took, so
    /// decoding never falls behind the voice.
    fn look(&mut self, at: Instant, over: bool) {
        let began = Instant::now();
        let now = self.decode(over, 0);
        let mut whole = self.hypothesis(&now);
        // A live reading that suddenly misses several words is a slip of the model; the next one has them again.
        let slip = !over && now.len() + 2 <= self.reading.len();
        if !slip {
            if over && now.len() >= self.fixed.words.len() { self.fixed.correct(&now) }
            self.fixed.grow(&now, &self.reading, self.heard.len());
            self.reading = now;
        }
        if !is_noise(&whole.text, whole.confidence) && !whole.text.is_empty() { (self.good, self.good_at) = (Some(whole.clone()), self.heard.len()) }
        else if over && let Some(good) = &self.good { whole = self.recover(good) }
        self.playback = echo::follows(&self.mic, &self.speakers) > PLAYBACK;
        // Half a sentence is often hesitant in English too, so it takes two bad looks in a row. A video is nobody's command.
        self.unsure = if whole.confidence < DOUBT { self.unsure + 1 } else { 0 };
        // Also while the cloud listens: when that answers late, a model that is only loaded then takes 3.7 s.
        self.doubt |= self.unsure > 1 && self.voiced >= HINDI && !only_stop(&whole.text) && !self.playback && self.peak >= WORTH_LOADING
            && self.shared.config.read().unwrap().secondary_enabled;
        // The first words are urgent. Later a look that is still running when the voice stops only delays the Final.
        let rest = if self.eager() { 1.0 } else if self.voiced < 30 { 1.2 } else { 2.0 };
        self.next_look = self.heard.len() + LOOK_EVERY.max((began.elapsed().as_secs_f32() * rest * asr::RATE as f32) as usize);
        if over { self.seen = Some(whole.clone()) }
        let sure = self.sure(&whole) && !slip;
        self.turn.looked(self.clock, &whole.text, sure);
        if !sure { return }
        // The same words again are news too: the runtime acts on what two readings in a row agree on.
        let text = whole.text;
        self.tell(text, false, at)
    }
    fn eager(&self) -> bool { self.busy && !self.turn.interrupted() }
    fn sure(&self, h: &Hypothesis) -> bool { !h.text.is_empty() && h.confidence >= if only_stop(&h.text) { 0.35 } else { 0.45 } }

    fn tell(&mut self, text: String, paused: bool, at: Instant) {
        let (guarded, playback) = self.scene();
        // Anyone may say stop, so that does not wait for the check whose voice it is.
        if guarded && only_stop(&text) {
            if self.turn.interrupt() { self.interrupt(at) }
            (self.emit)(VoiceEvent::Partial { utterance: self.shared.utterance.load(SeqCst), text: text.clone(), audio_lag_ms: ms(at.elapsed()), paused });
        }
        let owner = self.is_owner();
        self.ours = owner;
        let sensitivity = self.shared.config.read().unwrap().sensitivity;
        if self.turn.partial(&text, &Scene { guarded, playback, owner, sensitivity }) { self.interrupt(at) }
        // While guarded, only a proven interruption is the user talking; anything else could be a video or someone else. The runtime
        // may act on a partial, so a stranger's words stay hidden too.
        if owner && (self.turn.interrupted() || !(guarded || playback)) {
            *self.shared.hint.lock().unwrap() = None;
            (self.emit)(VoiceEvent::Partial { utterance: self.shared.utterance.load(SeqCst), text, audio_lag_ms: ms(at.elapsed()), paused });
        }
    }

    /// All words so far: read again from the last long pause (`whole`), or only the open ones. `pad` adds silence.
    fn decode(&self, whole: bool, pad: usize) -> Vec<Word> {
        let f = &self.fixed;
        let (kept, open, from) = if whole { (f.settled.0, f.settled.1, f.settled.1) } else { (f.words.len(), f.open, f.open.saturating_sub(CONTEXT).max(f.settled.1)) };
        let mut all = f.words[..kept].to_vec();
        let read = self.model.words(&[&self.heard[from..], &vec![0.0; pad]].concat(), &self.hotwords).into_iter().map(|w| Word { start: w.start + from, ..w });
        all.extend(read.filter(|w| kept == 0 || from == open || w.start + JITTER >= open));
        all
    }
    fn hypothesis(&self, words: &[Word]) -> Hypothesis {
        let h = read(words);
        Hypothesis { text: canonical(h.text), ..h }
    }
    /// Words were heard, yet the last decode lost them: a little more silence usually brings them back. Otherwise the
    /// last good reading stands, as an uncertain one. A lone word that vanished was most likely a noise.
    fn recover(&self, good: &Hypothesis) -> Hypothesis {
        let h = self.hypothesis(&self.decode(true, 3200));
        if !h.text.is_empty() && !is_noise(&h.text, h.confidence) { return h }
        if good.text.split_whitespace().count() < 2 && !only_stop(&good.text) { return h }
        Hypothesis { text: good.text.clone(), confidence: good.confidence.min(UNCERTAIN - 0.01) }
    }

    /// Whether words must earn an interruption, and whether the sound comes from the speakers.
    fn scene(&self) -> (bool, bool) { (self.busy, echo::follows(&self.mic, &self.speakers) > PLAYBACK) }

    /// `None` also when the model cannot be loaded, so that nobody passes for the owner.
    fn embed(&self, pcm: &[f32]) -> Option<Vec<f32>> {
        if self.speaker.get().is_none() {
            let file = Path::new(&self.shared.config.read().unwrap().model_dir).join("speaker.onnx");
            let _ = self.speaker.set(Speaker::load(&file).inspect_err(|e| tracing::warn!("{e:#}")).ok()?);
        }
        self.speaker.get()?.embed(pcm)
    }

    fn is_owner(&self) -> bool {
        if self.training.is_some() { return true }
        let Some(p) = self.shared.profile.read().unwrap().clone() else { return true };
        if self.shared.config.read().unwrap().verify_speaker { return self.embed(&self.heard).is_some_and(|e| speaker::similarity(&p, &e) >= SAME_SPEAKER) }
        self.ear.same > 1 || self.likeness(&self.heard[self.heard.len().saturating_sub(VOICE_SAMPLE)..]) >= SOMEONE_ELSE
    }

    fn interrupt(&self, at: Instant) {
        let latency_ms = (self.clock - self.turn.started() + VAD_ONSET_MS) as f32 + ms(at.elapsed());
        (self.emit)(VoiceEvent::Interruption { utterance: self.shared.utterance.load(SeqCst), latency_ms });
    }

    fn finish(&mut self, at: Instant) {
        let mut h = self.seen.take().unwrap_or_else(|| self.hypothesis(&self.decode(true, 0)));
        // Words that were clear a moment ago must not be lost with one bad last reading.
        if (h.text.is_empty() || is_noise(&h.text, h.confidence)) && let Some(good) = self.good.take() { h = self.recover(&good) }
        // Matching the short list of stop words is certainty enough: stopping must not wait for a second opinion.
        if only_stop(&h.text) && !is_noise(&h.text, h.confidence) { h.confidence = h.confidence.max(UNCERTAIN) }
        let utterance = self.shared.utterance.load(SeqCst);
        let since = (self.clock - self.turn.last_voice() + VAD_HANGOVER_MS) as f32;
        let (guarded, playback) = self.scene();
        let owner = self.is_owner() || self.ear.unknown(self.voiced) && !self.shared.config.read().unwrap().verify_speaker;
        let sensitivity = self.shared.config.read().unwrap().sensitivity;
        let sure = !is_noise(&h.text, h.confidence);
        let latency_ms = (self.clock - self.turn.started() + VAD_ONSET_MS) as f32 + ms(at.elapsed());
        let interrupted = self.turn.interrupted();
        let verdict = self.turn.end(if sure { &h.text } else { "" }, &Scene { guarded, playback, owner, sensitivity });
        self.ours = owner;
        self.playback |= playback;
        if !self.asked { self.ask_cloud() }
        if matches!(verdict, Err("playback" | "other speaker")) && self.clouded > 0 { self.cloud.send(Order::Drop(utterance)); self.clouded = usize::MAX }
        // Stopping never waits.
        let clouded = self.asked && self.clouded < usize::MAX && self.cloud.usable() && !only_stop(&h.text);
        let heard = std::mem::take(&mut self.heard);
        if let Some(t) = &mut self.training { t.last.clone_from(&heard) }
        let voice_end = at - Duration::from_millis(since as u64);
        let slight = self.voiced < HINDI || self.peak < WORTH_LOADING;
        if let Ok(true) = verdict { (self.emit)(VoiceEvent::Interruption { utterance, latency_ms }) }
        if clouded {
            self.waiting = Some(Waiting { utterance, until: Instant::now() + CLOUD_WAIT, voice_end, first: verdict.is_ok().then_some(h), heard, slight, guarded, interrupted: interrupted || verdict == Ok(true) });
            if !self.owed { self.settle() }
            return;
        }
        let second = self.shared.config.read().unwrap().secondary_enabled;
        let reason = match verdict {
            // Parakeet often stays silent on Hindi, so real talking without words goes to the model that knows it.
            Err(_) if (!sure || h.text.is_empty()) && second && owner && !playback && self.voiced >= HINDI => return self.ask(utterance, None, &heard, slight, voice_end),
            Err(_) if !sure && !h.text.is_empty() => "unclear sound",
            Err(r) => r,
            Ok(_) => return self.finished(utterance, h, &heard, slight, voice_end),
        };
        (self.emit)(VoiceEvent::Rejected { utterance, reason: reason.into() });
    }

    /// The microphone was switched off.
    fn silence(&mut self) {
        if self.turn.releasing() { self.finish(Instant::now()) }
        self.drop_turn("stopped listening");
        self.pending.clear(); self.recent.clear(); self.mic.clear();
        self.vad.reset();
    }

    fn drop_turn(&mut self, reason: &str) {
        if self.turn.active() { (self.emit)(VoiceEvent::Rejected { utterance: self.shared.utterance.load(SeqCst), reason: reason.into() }) }
        if self.turn.active() && self.clouded > 0 { self.cloud.send(Order::Drop(self.shared.utterance.load(SeqCst))) }
        self.turn.reset();
        self.ear = Ear::default();
        self.heard.clear();
    }
}

fn ms(d: Duration) -> f32 { d.as_secs_f32() * 1e3 }

/// The model knows 40 languages and drifts into others on short clips; the user speaks English and one more.
fn plausible(h: &Hypothesis, language: &str) -> bool {
    let letters = match language { "en" => '\0'..='\0', "hi" => '\u{900}'..='\u{97f}', "ru" | "uk" => '\u{400}'..='\u{4ff}', _ => '\u{c0}'..='\u{17f}' };
    !is_noise(&h.text, h.confidence) && h.text.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_ascii() || letters.contains(&c))
}

/// The second model takes about 0.8 GB. Where that is not to be had, its library ends the whole program instead of reporting it.
fn room() -> bool {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let ok = unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() && m.ullAvailPhys.min(m.ullAvailPageFile) > 1_300 << 20;
    if !ok { tracing::warn!("too little free memory for the second speech model"); }
    ok
}

/// The multilingual model and what it has to hear.
#[derive(Default)]
struct Helper { dir: Option<PathBuf>, model: Option<Streaming>, loading: Option<mpsc::Receiver<Result<Streaming>>>, stream: Option<Stream>, utterance: u64, waiting: Vec<f32> }

impl Helper {
    /// Takes more audio of an utterance and starts loading the model if need be, but not for a `slight` one.
    fn hear(&mut self, utterance: u64, pcm: &[f32], slight: bool) {
        if slight && self.model.is_none() && self.loading.is_none() { return }
        if self.utterance != utterance { (self.utterance, self.stream) = (utterance, None); self.waiting.clear() }
        self.waiting.extend_from_slice(pcm);
        if self.model.is_none() && self.loading.is_none() && let Some(dir) = self.dir.clone() && room() {
            let (tx, rx) = mpsc::channel();
            self.loading = Some(rx);
            // One thread keeps up with speech twice over, and this way it never slows down the first model.
            thread::spawn(move || { calm(); let _ = tx.send(Streaming::load(&dir, 1)); });
        }
    }
    /// Waits for the model until `patience` runs out.
    fn ready(&mut self, patience: Duration, emit: &Emit) -> bool {
        let Some(rx) = &self.loading else { return self.model.is_some() };
        match rx.recv_timeout(patience) {
            Ok(Ok(m)) => { self.model = Some(m); self.loading = None }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            // Not tried again until the settings change.
            failed => { (self.loading, self.dir) = (None, None); emit(VoiceEvent::Error { message: format!("second speech model: {}", failed.map_or_else(|e| e.to_string(), |r| r.err().map_or(String::new(), |e| format!("{e:#}")))) }) }
        }
        self.model.is_some()
    }
    /// Decodes what is waiting, for as long as `current` holds. True when all of it was heard.
    fn decode(&mut self, current: &dyn Fn() -> bool) -> bool {
        let Some(m) = &self.model else { return false };
        let s = self.stream.get_or_insert_with(|| m.stream("", Some("auto")));
        std::mem::take(&mut self.waiting).chunks(asr::RATE as usize / 2).all(|c| current() && { s.accept(c); true })
    }
}

fn calm() { unsafe { let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); } }

/// Decodes uncertain utterances with the multilingual model, away from the live path.
fn second_opinion(shared: &Shared, emit: &Emit, jobs: &mpsc::Receiver<Second>) {
    calm();
    let mut helper = Helper::default();
    loop {
        let job = match jobs.recv_timeout(KEEP) {
            Ok(job) => job,
            Err(mpsc::RecvTimeoutError::Timeout) => { helper = Helper { dir: helper.dir.take(), ..Helper::default() }; continue }
            Err(_) => return,
        };
        let newest = |utterance| shared.utterance.load(SeqCst) == utterance && !shared.quit.load(SeqCst);
        match job {
            Second::Model(dir) => helper = Helper { dir, ..Helper::default() },
            Second::Hear { utterance, pcm } => {
                helper.hear(utterance, &pcm, false);
                if helper.ready(Duration::ZERO, emit) { helper.decode(&|| newest(utterance)); }
            }
            Second::Decode { utterance, pcm, slight, first, voice_end, asked } => {
                // The user's words that nobody has read yet are not lost because a television goes on after them.
                let owed = first.is_none() && shared.profile.read().unwrap().is_some();
                let wanted = || newest(utterance) || owed && !shared.quit.load(SeqCst);
                if !wanted() { continue }
                helper.hear(utterance, &pcm, slight);
                let in_time = || (owed || asked.elapsed() < LATE) && wanted();
                let heard = helper.ready(LATE.saturating_sub(asked.elapsed()), emit) && helper.decode(&in_time);
                let better = helper.stream.take().filter(|_| heard).map(Stream::finish).filter(|h| plausible(h, &shared.config.read().unwrap().language))
                    // Where the first model heard nothing, one word is more likely a laugh than a sentence.
                    .filter(|h| first.is_some() || h.text.split_whitespace().count() > 1);
                if !wanted() { continue }
                let alternatives = first.iter().map(|h| h.text.clone()).collect();
                match better.or(first) {
                    Some(h) => emit(VoiceEvent::Final { utterance, text: canonical(h.text), confidence: h.confidence, alternatives, since_speech_end_ms: ms(voice_end.elapsed()), secondary: true }),
                    None => emit(VoiceEvent::Rejected { utterance, reason: "no words".into() }),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_languages_of_the_user_are_believed() {
        let h = |text: &str, language| plausible(&Hypothesis { text: text.into(), confidence: 0.95 }, language);
        for (text, language) in [("open the browser", "en"), ("ब्राउज़र खोलो", "hi"), ("abre el menú", "es"), ("öffne das Menü", "de"), ("otwórz stronę główną", "pl"), ("открой браузер", "ru"), ("відкрий їхню сторінку", "uk")] {
            assert!(h(text, language), "{text}");
            assert!(language == "en" || !h(text, "en"), "{text}");
        }
        assert!(!h("открой браузер", "es") && !h("ब्राउज़र खोलो", "es") && !h("브라우저 열어", "hi"));
    }
    #[test]
    fn a_slight_utterance_loads_nothing_and_never_gets_the_words_before_it() {
        let mut h = Helper { dir: Some("nowhere".into()), ..Helper::default() };
        h.hear(1, &[0.1], true);
        assert!(h.loading.is_none());
        h.hear(2, &[0.2], false);
        assert!(h.loading.is_some());
        h.hear(3, &[0.3], true);
        assert_eq!(h.waiting, [0.3]);
    }
    #[test]
    fn a_few_words_pass_unless_they_are_known_to_be_someone_elses() {
        let mut ear = Ear::default();
        assert!(ear.unknown(VOICE_KNOWN - 1) && !ear.unknown(VOICE_KNOWN));
        ear.strange = 2;
        assert!(!ear.unknown(VOICE_KNOWN - 1));
    }
    #[test]
    fn the_users_words_end_where_the_quieter_voice_goes_on() {
        // A pause for breath, the last word, and then a television at a third of the loudness.
        let heard: Vec<f32> = [(1_000, 0.1), (400, 0.0), (600, 0.1), (1_600, 0.03)].iter().flat_map(|(ms, v)| vec![*v; 16 * ms]).collect();
        let cut = took_over(&heard, 16 * 900, 16 * 2_400) / 16;
        assert!((1_900..2_150).contains(&cut), "{cut}");
    }
    #[test]
    fn only_old_words_that_two_looks_agree_on_are_fixed() {
        let say = |t: &str| t.split(' ').enumerate().map(|(i, w)| Word { text: w.into(), start: i * 16 * 400, log_prob: -0.1, pieces: 1 }).collect::<Vec<_>>();
        let mut f = Fixed::default();
        f.grow(&say("open YouTube. and"), &say("open YouTube"), 16 * 1_200);
        assert!(f.words.is_empty(), "too short");
        f.grow(&say("open YouTube. and then play"), &say("open YouTube and them"), 16 * 2_000);
        assert_eq!((read(&f.words).text.as_str(), f.open), ("open YouTube and", 3 * 16 * 400));
        f.grow(&say("open YouTube and then play some"), &say("open YouTube and when pay"), 16 * 4_000);
        assert_eq!(f.words.len(), 3, "the newer words changed");
    }
}
