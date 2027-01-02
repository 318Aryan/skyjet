//! Searching the user's files by name: the part that is the same on every system.
use anyhow::{Result, ensure};
use skyfall_core::Permit;
use std::{collections::HashSet, path::{Path, PathBuf}, sync::mpsc::{Sender, channel}, time::{Duration, Instant}};

const MAX_HITS: usize = 20;
/// Enough to rank from.
const MAX_CANDIDATES: usize = 200;

fn words(q: &str) -> Vec<String> { q.split_whitespace().map(str::to_lowercase).collect() }
fn matches(name: &str, words: &[String]) -> bool { let n = name.to_lowercase(); words.iter().all(|w| n.contains(w)) }

/// Lower is better: exact name, then prefix, then the rest; short names first.
fn rank(p: &Path, q: &str) -> (u8, usize) {
    let l = |s: Option<&std::ffi::OsStr>| s.map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let (stem, name) = (l(p.file_stem()), l(p.file_name()));
    let q = q.trim().to_lowercase();
    (if stem == q || name == q { 0 } else if name.starts_with(&q) { 1 } else { 2 }, name.len())
}

fn hidden(p: &Path) -> bool {
    p.components().any(|c| { let c = c.as_os_str().to_string_lossy().to_lowercase(); (if cfg!(windows) { c == "appdata" } else { c == "library" }) || c == "node_modules" || c.starts_with('.') || c.starts_with('$') })
}

/// Breadth first, so that files near the top of the user's folders come before deep project trees.
fn walk(roots: Vec<PathBuf>, words: &[String], end: Instant, mut found: impl FnMut(PathBuf) -> bool) {
    let mut queue = std::collections::VecDeque::from(roots);
    while let Some(dir) = queue.pop_front() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if Instant::now() > end { return; }
            let p = e.path();
            if hidden(Path::new(&e.file_name())) { continue; }
            // `file_type` does not follow links, so loops are impossible.
            if e.file_type().is_ok_and(|t| t.is_dir()) { queue.push_back(p.clone()); }
            if matches(&e.file_name().to_string_lossy(), words) && !found(p) { return; }
        }
    }
}

/// `index`: what the system already knows; the folders themselves are looked through only if that finds nothing.
pub fn search_in(home: PathBuf, query: &str, permit: &Permit, index: fn(&Path, &[String], &Sender<PathBuf>) -> Result<()>) -> Result<Vec<PathBuf>> {
    let w = words(query);
    ensure!(!w.is_empty(), "say what to search for");
    permit.check()?;
    let end = Instant::now() + Duration::from_millis(1500);
    let (tx, rx) = channel();
    let (dir, terms) = (home.clone(), w.clone());
    // Left behind if it is slow; it stops at the next hit once nobody listens.
    std::thread::spawn(move || if let Err(e) = index(&dir, &terms, &tx) { tracing::warn!("the search index failed: {e:#}") });
    let mut hits: Vec<PathBuf> = vec![];
    let mut seen = HashSet::new();
    let mut add = |hits: &mut Vec<PathBuf>, p: PathBuf| {
        if p.strip_prefix(&home).is_ok_and(|r| !hidden(r)) && p.symlink_metadata().is_ok() && seen.insert(p.clone()) { hits.push(p); }
        hits.len() < MAX_CANDIDATES
    };
    while let Ok(p) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
        if permit.cancelled() || !add(&mut hits, p) { break; }
    }
    permit.check()?;
    if hits.is_empty() {
        walk(vec![home.clone()], &w, Instant::now() + Duration::from_millis(1500), |p| !permit.cancelled() && add(&mut hits, p));
        permit.check()?;
    }
    hits.sort_by_key(|p| rank(p, query));
    hits.truncate(MAX_HITS);
    Ok(hits)
}

/// For the user, and as data for the AI.
pub fn told(query: &str, hits: &[PathBuf]) -> (String, serde_json::Value) {
    let data = hits.iter().map(|p| serde_json::json!({ "path": p, "name": p.file_name().map(|n| n.to_string_lossy()) })).collect();
    (format!("Found {} for \"{query}\"", match hits.len() { 1 => "1 item".into(), n => format!("{n} items") }), data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranking_and_filters() {
        let mut v: Vec<PathBuf> = ["my budget old.xlsx", "budget 2024.xlsx", "Budget.xlsx"].map(PathBuf::from).into();
        v.sort_by_key(|p| rank(p, "budget"));
        assert_eq!(v[0], Path::new("Budget.xlsx"));
        assert_eq!(v[1], Path::new("budget 2024.xlsx"));
        assert!(matches("Tax Report.pdf", &words("report tax")) && !matches("Tax.pdf", &words("report tax")));
        assert!(hidden(&Path::new(if cfg!(windows) { "AppData" } else { "Library" }).join("x")) && hidden(Path::new(".git")) && !hidden(&Path::new("Documents").join("x")));
    }

    #[test]
    fn walk_finds_nested_files() {
        let d = std::env::temp_dir().join(format!("skyfall-walk-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("a/b/Quarterly Plan.txt"), "x").unwrap();
        let mut got = vec![];
        walk(vec![d.clone()], &words("plan quarterly"), Instant::now() + Duration::from_secs(5), |p| { got.push(p); true });
        assert_eq!(got, [d.join("a/b/Quarterly Plan.txt")]);
        std::fs::remove_dir_all(d).unwrap();
    }
}
