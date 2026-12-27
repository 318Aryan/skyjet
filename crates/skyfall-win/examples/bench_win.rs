//! Latency of common operations against two Character Map windows that it opens and closes itself.
//! cargo run --release -p skyfall-win --example bench_win
use skyfall_core::*;
use skyfall_win::WinDesktop;
use std::{process::{Child, Command}, time::{Duration, Instant}};

struct Apps(Vec<Child>);
impl Drop for Apps { fn drop(&mut self) { for c in &mut self.0 { let _ = c.kill(); } } }

fn bench(name: &str, runs: usize, mut f: impl FnMut(usize)) {
    let mut ms: Vec<f64> = (0..runs).map(|i| { let t = Instant::now(); f(i); t.elapsed().as_secs_f64() * 1000.0 }).collect();
    ms.sort_by(f64::total_cmp);
    let p = |q: f64| ms[((runs as f64 * q).ceil() as usize).clamp(1, runs) - 1];
    println!("{name:<28} n={runs:<4} P50 {:>8.2}  P95 {:>8.2}  P99 {:>8.2} ms", p(0.50), p(0.95), p(0.99));
}

fn main() -> anyhow::Result<()> {
    let d = WinDesktop::new()?;
    let gate = Gate::new();
    let run = |a: Action| d.execute(&a, &gate.permit());
    let t = Instant::now();
    println!("first app listing: {} apps, {:.0} ms", d.apps().len(), t.elapsed().as_secs_f64() * 1000.0);

    let apps = Apps((0..2).map(|_| Command::new("charmap.exe").spawn()).collect::<Result<_, _>>()?);
    let pids: Vec<u32> = apps.0.iter().map(Child::id).collect();
    let find = || d.context().windows.into_iter().filter(|w| pids.contains(&w.pid)).map(|w| w.hwnd).collect::<Vec<_>>();
    let end = Instant::now() + Duration::from_secs(10);
    while find().len() < 2 && Instant::now() < end { std::thread::sleep(Duration::from_millis(50)); }
    let win = find();
    anyhow::ensure!(win.len() == 2, "Character Map did not open");

    bench("context", 300, |_| { d.context(); });
    bench("apps", 300, |_| { d.apps(); });
    bench("focus (verified)", 60, |i| { let o = run(Action::FocusWindow { hwnd: win[i % 2], title: String::new() }).unwrap(); assert!(o.verified); });
    bench("hotkey send", 100, |_| { run(Action::Hotkey { keys: vec!["f24".into()] }).unwrap(); });

    let level = run(Action::Volume { op: VolumeOp::Down(0) })?.detail;
    match level.trim_start_matches("Volume is ").trim_end_matches('%').parse::<u8>() {
        Ok(v) => {
            let other = if v == 0 { 1 } else { v - 1 };
            bench("volume set (verified)", 100, |i| { assert!(run(Action::Volume { op: VolumeOp::Set(if i % 2 == 0 { other } else { v }) }).unwrap().verified); });
        }
        Err(_) => println!("volume skipped: {level}"),
    }
    println!("inspect finds {} elements", d.inspect(win[0])?.len());
    bench("inspect", 60, |_| { d.inspect(win[0]).unwrap(); });
    bench("focused element", 100, |_| { d.focused_element().unwrap(); });
    let private = ["keepass".to_string()];
    bench("screenshot monitor 1568", 40, |_| { d.screenshot(ShotTarget::Monitor { index: 0 }, 1568, &private).unwrap(); });
    bench("screenshot window", 40, |_| { d.screenshot(ShotTarget::Window { hwnd: win[0] }, 1568, &private).unwrap(); });
    Ok(())
}
