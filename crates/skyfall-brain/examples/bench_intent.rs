//! resolve() latency with 300 apps and 30 windows, over every utterance in the labelled sets.
use skyfall_brain::{Brain, Input, MemorySnapshot, Recent};
use skyfall_core::{AppEntry, DesktopContext, Rect, WindowInfo, metrics::summarize};
use std::{hint::black_box, time::Instant};

fn main() {
    let apps: Vec<AppEntry> = (0..300).map(|i| AppEntry { id: format!("id{i}"), name: format!("{} {} {i}", ["Contoso", "Fabrikam", "Northwind"][i % 3], ["Studio", "Editor Pro", "Media Player"][i / 3 % 3]), aliases: vec![] }).collect();
    let windows = (0..30).map(|i| WindowInfo { hwnd: i, title: format!("Document {i} about quarterly planning - Contoso Studio"), app: format!("contoso{i}"), foreground: i == 0, rect: Rect { x: 0, y: 0, w: 800, h: 600 }, ..Default::default() }).collect();
    let (ctx, recent) = (DesktopContext { windows }, Recent::default());
    let memory = MemorySnapshot { vocabulary: (0..50).map(|i| format!("Project{i}")).collect(), ..Default::default() };
    let t = Instant::now();
    let mut brain = Brain::new(&memory);
    brain.set_apps(&apps);
    println!("rebuild: {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
    let texts: Vec<&str> = [include_str!("../tests/commands.tsv"), include_str!("../tests/speech_dev.tsv"), include_str!("../tests/speech_heldout.tsv")].iter().flat_map(|f| f.lines()).filter(|l| !l.starts_with('#')).filter_map(|l| l.rsplit('\t').next()).collect();
    let run = |text: &str| { let t = Instant::now(); black_box(brain.resolve(&Input { text, alternatives: &[], partial: false, asr_confidence: 0.9, ctx: &ctx, recent: &recent })); t.elapsed().as_secs_f64() * 1e3 };
    println!("first call: {:.2} ms", run("open gmail"));
    let s = summarize("resolve", (0..20).flat_map(|_| texts.iter().map(|t| run(t)).collect::<Vec<_>>()));
    println!("{} calls: P50 {:.3} ms, P95 {:.3} ms, P99 {:.3} ms, max {:.3} ms", s.count, s.p50_ms, s.p95_ms, s.p99_ms, s.max_ms);

    // Partials: every beginning of every sentence with several commands.
    let sentences: Vec<&str> = [include_str!("../tests/plan_dev.tsv"), include_str!("../tests/plan_heldout.tsv")].iter().flat_map(|f| f.lines()).filter(|l| !l.starts_with('#')).filter_map(|l| l.rsplit('\t').next()).collect();
    for partial in [true, false] {
        let run = |text: &str| { let t = Instant::now(); black_box(brain.plan(&Input { text, alternatives: &[], partial, asr_confidence: 0.9, ctx: &ctx, recent: &recent })); t.elapsed().as_secs_f64() * 1e3 };
        let mut texts: Vec<String> = sentences.iter().map(|s| s.to_string()).collect();
        if partial { texts = sentences.iter().flat_map(|s| { let w: Vec<&str> = s.split(' ').collect(); (1..=w.len()).map(|n| w[..n].join(" ")).collect::<Vec<_>>() }).collect(); }
        let s = summarize("plan", (0..20).flat_map(|_| texts.iter().map(|t| run(t)).collect::<Vec<_>>()));
        println!("plan, partial {partial}: {} calls: P50 {:.3} ms, P95 {:.3} ms, P99 {:.3} ms, max {:.3} ms", s.count, s.p50_ms, s.p95_ms, s.p99_ms, s.max_ms);
    }
}
