use serde::Serialize;
use std::{collections::{BTreeMap, VecDeque}, sync::Mutex, time::Duration};

const KEEP: usize = 2048;

/// Rolling latency samples per named operation.
#[derive(Default)]
pub struct Metrics(Mutex<BTreeMap<String, VecDeque<f64>>>);

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Summary { pub name: String, pub count: usize, pub p50_ms: f64, pub p95_ms: f64, pub p99_ms: f64, pub max_ms: f64 }

impl Metrics {
    pub fn record(&self, name: &str, d: Duration) {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let q = m.entry(name.to_owned()).or_default();
        if q.len() == KEEP { q.pop_front(); }
        q.push_back(d.as_secs_f64() * 1e3);
    }
    pub fn summary(&self) -> Vec<Summary> {
        let m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        m.iter().map(|(n, q)| summarize(n, q.iter().copied())).collect()
    }
}

/// Nearest-rank percentiles.
pub fn summarize(name: &str, samples: impl IntoIterator<Item = f64>) -> Summary {
    let mut v: Vec<f64> = samples.into_iter().collect();
    v.sort_by(f64::total_cmp);
    let at = |p: f64| v.get(((p * v.len() as f64).ceil() as usize).saturating_sub(1)).copied().unwrap_or(0.0);
    Summary { name: name.to_owned(), count: v.len(), p50_ms: at(0.50), p95_ms: at(0.95), p99_ms: at(0.99), max_ms: at(1.0) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nearest_rank() {
        let s = super::summarize("x", (1..=100).map(f64::from));
        assert_eq!((s.p50_ms, s.p95_ms, s.p99_ms, s.max_ms), (50.0, 95.0, 99.0, 100.0));
        assert_eq!(super::summarize("x", []).p50_ms, 0.0);
    }
}
