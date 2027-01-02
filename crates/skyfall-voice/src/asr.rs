//! Speech recognisers. `Offline` (Parakeet) re-reads the growing utterance for partials and finals; `Tiny` is the second opinion.
use anyhow::{Context, Result};
use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig, OfflineRecognizerResult, OfflineTransducerModelConfig, OfflineWhisperModelConfig};
use std::{collections::HashSet, path::{Path, PathBuf}};

pub const RATE: i32 = 16_000;
const HOTWORD_BOOST: f32 = 2.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hypothesis {
    pub text: String,
    /// Geometric mean token probability, 0..1. 0 when there is no text.
    pub confidence: f32,
}

/// One recognised word: where it begins, in samples, and the log probability of its pieces.
#[derive(Clone, Debug, PartialEq)]
pub struct Word { pub text: String, pub start: usize, pub log_prob: f32, pub pieces: usize }

pub fn read(words: &[Word]) -> Hypothesis {
    let n: usize = words.iter().map(|w| w.pieces).sum();
    if n == 0 { return Hypothesis::default() }
    Hypothesis { text: words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "), confidence: (words.iter().map(|w| w.log_prob).sum::<f32>() / n as f32).exp() }
}

/// First file in `dir` whose name contains `part` and ends in `.onnx`; `int8` is preferred.
fn model_file(dir: &Path, part: &str) -> Result<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir).with_context(|| format!("no model folder {}", dir.display()))?
        .flatten().map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.contains(part) && n.ends_with(".onnx"))).collect();
    found.sort_by_key(|p| !p.to_string_lossy().contains("int8"));
    found.into_iter().next().with_context(|| format!("no {part} model in {}", dir.display()))
}
fn text_path(p: PathBuf) -> String { p.to_string_lossy().into_owned() }

/// Spells phrases in the model's own word pieces, which is the form hotwords need. Longest piece first; phrases the
/// model cannot spell are dropped, because one unknown piece makes sherpa-onnx ignore the whole list.
fn spell(pieces: &HashSet<String>, phrases: &[String]) -> String {
    let one = |phrase: &str| -> Option<String> {
        let text: Vec<char> = phrase.split_whitespace().flat_map(|w| std::iter::once('▁').chain(w.chars())).collect();
        let (mut i, mut out) = (0, Vec::new());
        while i < text.len() {
            let (n, piece) = (1..=text.len().min(i + 16) - i).rev().map(|n| (n, text[i..i + n].iter().collect::<String>())).find(|(_, p)| pieces.contains(p))?;
            out.push(piece);
            i += n;
        }
        (!out.is_empty()).then(|| out.join(" "))
    };
    phrases.iter().filter_map(|p| one(p)).collect::<Vec<_>>().join("/")
}
fn read_pieces(tokens: &Path) -> Result<HashSet<String>> {
    Ok(std::fs::read_to_string(tokens)?.lines().filter_map(|l| l.rsplit_once(' ')).map(|(p, _)| p.to_owned()).collect())
}

/// sherpa-onnx reads onnxruntime's options from a file named after the provider. Measured on Parakeet: without the arena
/// and memory patterns it needs 65 MB less at the same speed. Threads that spin for 200 µs, not without limit, use a third
/// of the processor time; not spinning at all made decoding 10% slower.
pub(crate) fn provider() -> String {
    let file = std::env::temp_dir().join("skyfall-onnxruntime.cfg");
    let options = "EnableCpuMemArena=0\nEnableMemPattern=0\nSessionConfig.session.intra_op.spin_duration_us=200\n";
    match std::fs::write(&file, options) {
        Ok(()) => format!("cpu:{}", file.display()),
        Err(e) => { tracing::warn!("default onnxruntime options: {e}"); "cpu".into() }
    }
}

fn hypothesis(text: &str, log_probs: &[f32]) -> Hypothesis {
    let text = text.trim().to_owned();
    let confidence = match (text.is_empty(), log_probs.is_empty()) {
        (true, _) => 0.0,
        (_, true) => 1.0,
        _ => (log_probs.iter().sum::<f32>() / log_probs.len() as f32).exp(),
    };
    Hypothesis { text, confidence }
}

/// Whole-clip recogniser: a NeMo transducer, or Whisper for the benchmark, whichever the folder holds.
pub struct Offline { rec: OfflineRecognizer, pieces: HashSet<String> }

impl Offline {
    pub fn load(dir: &Path, threads: i32, language: &str, beam: bool) -> Result<Self> {
        let mut cfg = OfflineRecognizerConfig::default();
        let m = &mut cfg.model_config;
        let (encoder, decoder) = (Some(text_path(model_file(dir, "encoder")?)), Some(text_path(model_file(dir, "decoder")?)));
        if let Ok(joiner) = model_file(dir, "joiner") {
            m.transducer = OfflineTransducerModelConfig { encoder, decoder, joiner: Some(text_path(joiner)) };
            m.model_type = Some("nemo_transducer".into());
        } else {
            m.whisper = OfflineWhisperModelConfig { encoder, decoder, language: Some(language.into()), task: Some("transcribe".into()), ..Default::default() };
        }
        let tokens = std::fs::read_dir(dir)?.flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with("tokens.txt"));
        let tokens = tokens.with_context(|| format!("no tokens.txt in {}", dir.display()))?;
        let pieces = read_pieces(&tokens)?;
        m.tokens = Some(text_path(tokens));
        m.num_threads = threads;
        m.provider = Some(provider());
        if beam { cfg.decoding_method = Some("modified_beam_search".into()); 
            // Four paths cost 30% more time and made no fewer errors on the tuning clips.
            cfg.max_active_paths = 2; cfg.hotwords_score = HOTWORD_BOOST; }
        OfflineRecognizer::create(&cfg).map(|rec| Self { rec, pieces }).with_context(|| format!("could not load the speech model in {}", dir.display()))
    }
    pub fn hotwords(&self, phrases: &[String]) -> String { spell(&self.pieces, phrases) }
    fn result(&self, pcm: &[f32], hotwords: &str) -> Option<OfflineRecognizerResult> {
        let s = if hotwords.is_empty() { self.rec.create_stream() } else { self.rec.create_stream_with_hotwords(hotwords) };
        s.accept_waveform(RATE, pcm);
        self.rec.decode(&s);
        s.get_result()
    }
    /// Only for models that give a time and a probability for every piece, as Parakeet does.
    pub fn words(&self, pcm: &[f32], hotwords: &str) -> Vec<Word> {
        let mut out: Vec<Word> = vec![];
        let Some(r) = self.result(pcm, hotwords) else { return out };
        for ((piece, at), p) in r.tokens.iter().zip(r.timestamps.iter().flatten()).zip(&r.ys_log_probs) {
            let text = piece.trim_start_matches([' ', '▁']);
            match out.last_mut() {
                Some(w) if text.len() == piece.len() || w.text.is_empty() => { w.text += text; w.log_prob += p; w.pieces += 1 }
                _ => out.push(Word { text: text.into(), start: (at * RATE as f32) as usize, log_prob: *p, pieces: 1 }),
            }
        }
        out.retain(|w| !w.text.is_empty());
        out
    }
    pub fn decode(&self, pcm: &[f32], hotwords: &str) -> Hypothesis {
        self.result(pcm, hotwords).map(|r| hypothesis(&r.text, &r.ys_log_probs)).unwrap_or_default()
    }
}

/// The second model: a TinyASR pack and the language it reads. The Hindi one also writes English, and a mixed sentence in both scripts.
pub struct Tiny(tinyasr::Models, String);

impl Tiny {
    pub fn load([model, vad]: &[PathBuf; 2], language: &str, threads: usize) -> Result<Self> {
        let mut m = tinyasr::Models::load_file(model, vad).map_err(|e| anyhow::anyhow!("{e}"))?;
        m.set_threads(threads);
        Ok(Self(m, if language == "en" { "hi" } else { language }.into()))
    }
    /// Goes sentence by sentence. `None` once `current` no longer holds.
    pub fn decode(&self, pcm: &[f32], current: &dyn Fn() -> bool) -> Option<String> {
        let mut t = tinyasr::Transcription::new(&self.0, &self.1, tinyasr::DEFAULT_BEAM).ok()?;
        t.push(pcm);
        t.finish();
        let mut text = String::new();
        for words in t {
            if !current() { return None }
            for w in words { if !w.join && !text.is_empty() { text.push(' ') } text.push_str(&w.text) }
        }
        Some(text)
    }
}

/// Reads a WAV file as 16 kHz mono.
pub fn read_wav(path: &Path) -> Result<Vec<f32>> {
    let w = sherpa_onnx::Wave::read(&path.to_string_lossy()).with_context(|| format!("not a readable 16-bit mono WAV: {}", path.display()))?;
    if w.sample_rate() == RATE { return Ok(w.samples().to_vec()) }
    let r = sherpa_onnx::LinearResampler::create(w.sample_rate(), RATE).context("unsupported sample rate")?;
    Ok(r.resample(w.samples(), true))
}
