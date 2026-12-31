use crate::memory::{Item, MemorySnapshot, is_web_url, parse_workflow, validate};
use anyhow::{Context, Result};
use rusqlite::{Connection, ErrorCode, params};
use serde::Serialize;
use skyjet_core::{Action, Origin, ui::{Settings, StepStatus}, lock};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

/// All of Skyjet's local data. Share it as `Arc<Store>`.
pub struct Store { db: Mutex<Connection>, path: PathBuf, notice: Option<String> }

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entry {
    /// Unix milliseconds.
    pub at: i64,
    pub label: String,
    pub status: String,
    pub origin: String,
}

const KEEP_ACTIONS: i64 = 10_000;
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS memory(id INTEGER PRIMARY KEY, kind TEXT NOT NULL, key TEXT NOT NULL COLLATE NOCASE, value TEXT NOT NULL, UNIQUE(kind, key));
CREATE TABLE IF NOT EXISTS tasks(id INTEGER PRIMARY KEY, at INTEGER NOT NULL, text TEXT NOT NULL, state TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS actions(id INTEGER PRIMARY KEY, at INTEGER NOT NULL, label TEXT NOT NULL, status TEXT NOT NULL, origin TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS settings(id INTEGER PRIMARY KEY CHECK(id = 1), json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS spent(day TEXT PRIMARY KEY, dollars REAL NOT NULL);";

fn now_ms() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64) }

fn connect(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA secure_delete=ON;")?;
    let check: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT), Some(check)));
    }
    db.execute_batch(SCHEMA)?;
    Ok(db)
}

fn corrupt(e: &rusqlite::Error) -> bool { matches!(e.sqlite_error_code(), Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)) }

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    s.into()
}

/// The snake_case name of a unit enum variant.
fn name_of<T: Serialize>(v: T) -> String { serde_json::to_value(v).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default() }

/// Describes an action without anything the user typed, searched for or was reading.
fn redacted(a: &Action) -> String {
    use Action::*;
    let chars = |t: &str| format!("{} characters", t.chars().count());
    match a {
        OpenUrl { url } => {
            let u = url.split(['?', '#']).next().unwrap_or_default();
            let (scheme, rest) = u.split_once("://").unwrap_or(("", u));
            let (host, path) = rest.split_once('/').map_or((rest, ""), |(h, p)| (h, p));
            format!("Open {scheme}://{}/{path}", host.rsplit('@').next().unwrap_or_default())
        }
        LaunchApp { name, .. } => format!("Open {name}"),
        OpenPath { path } => format!("Open {path}"),
        SearchFiles { .. } => "Search files".into(),
        FocusWindow { .. } => "Switch window".into(),
        PreviousWindow => "Previous window".into(),
        Window { op, .. } => format!("Window: {}", name_of(op)),
        Volume { op } => format!("Volume: {op:?}"),
        Brightness { op } => format!("Brightness: {op:?}"),
        Media { op } => format!("Media: {}", name_of(op)),
        // A lone character key is typing.
        Hotkey { keys } if keys.len() == 1 && keys[0].chars().count() == 1 => "Press a key".into(),
        Hotkey { keys } => format!("Press {}", keys.join("+")),
        TypeText { text } => format!("Type text ({})", chars(text)),
        InvokeElement { .. } => "Use a control".into(),
        SetElementText { text, .. } => format!("Fill a field ({})", chars(text)),
        Click { .. } => "Click".into(),
        MoveCursor { .. } => "Move the pointer".into(),
        Scroll { .. } => "Scroll".into(),
        Drag { .. } => "Drag".into(),
        Record { seconds: 0, .. } => "Save a picture".into(),
        Record { seconds, monitor, .. } => format!("Record the {} for {seconds} s", if monitor.is_some() { "screen" } else { "window" }),
        CreateFile { path, .. } => format!("Create file {path}"),
        CreateFolder { path } => format!("Create folder {path}"),
        MovePath { from, to } => format!("Move {from} to {to}"),
        CopyPath { from, to } => format!("Copy {from} to {to}"),
        DeletePath { path, permanent } => format!("{} {path}", if *permanent { "Permanently delete" } else { "Recycle" }),
    }
}

impl Store {
    /// A damaged file is renamed, never deleted; `notice` then says where it went.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(dir) = path.parent() { std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?; }
        let (db, notice) = match connect(&path) {
            Ok(db) => (db, None),
            Err(e) if corrupt(&e) => {
                let aside = with_suffix(&path, &format!(".corrupt-{}", now_ms()));
                std::fs::rename(&path, &aside).with_context(|| format!("{} is damaged ({e}) and could not be moved aside", path.display()))?;
                // A stale WAL would be replayed into the new database.
                for s in ["-wal", "-shm"] {
                    let side = with_suffix(&path, s);
                    if side.exists() { std::fs::rename(&side, with_suffix(&aside, s))?; }
                }
                let note = format!("Skyjet's saved data was damaged ({e}). It was kept at {} and a new file was started.", aside.display());
                tracing::error!("{note}");
                (connect(&path)?, Some(note))
            }
            Err(e) => return Err(e).with_context(|| format!("cannot open {}", path.display())),
        };
        Ok(Self { db: Mutex::new(db), path, notice })
    }

    /// A copy at `to`, which is whole or not there at all. `from` may be open elsewhere.
    pub fn copy(from: &Path, to: &Path) -> Result<()> {
        let part = with_suffix(to, ".part");
        if part.exists() { std::fs::remove_file(&part)?; }
        let whole = Connection::open(from).and_then(|db| {
            db.busy_timeout(std::time::Duration::from_secs(5))?;
            db.execute("VACUUM INTO ?", [part.to_string_lossy()])
        });
        match whole {
            Ok(_) => {}
            // `open` then puts it aside and says so.
            Err(e) if corrupt(&e) => { std::fs::copy(from, &part)?; }
            Err(e) => {
                // On a full disk the unfinished copy would take the last room.
                let _ = std::fs::remove_file(&part);
                return Err(e).with_context(|| format!("cannot copy {}", from.display()));
            }
        }
        // Otherwise a power cut could leave a finished name on an unfinished file.
        std::fs::File::options().write(true).open(&part)?.sync_all()?;
        Ok(std::fs::rename(&part, to)?)
    }

    /// Set when the previous database was damaged. Show it to the user.
    pub fn notice(&self) -> Option<&str> { self.notice.as_deref() }

    fn db(&self) -> MutexGuard<'_, Connection> { lock(&self.db) }

    pub fn list(&self, kind: &str) -> Result<Vec<Item>> {
        let db = self.db();
        let mut q = db.prepare_cached("SELECT id, key, value FROM memory WHERE kind = ? ORDER BY key")?;
        let rows = q.query_map([kind], |r| Ok(Item { id: r.get(0)?, key: r.get(1)?, value: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Saves or replaces the item with this kind and key (case-insensitive).
    pub fn put(&self, kind: &str, key: &str, value: &str) -> Result<i64> {
        let (key, value) = validate(kind, key, value)?;
        Ok(self.db().query_row(
            "INSERT INTO memory(kind, key, value) VALUES(?1, ?2, ?3) ON CONFLICT(kind, key) DO UPDATE SET key = ?2, value = ?3 RETURNING id",
            params![kind, key, value], |r| r.get(0))?)
    }

    pub fn delete(&self, id: i64) -> Result<bool> {
        let db = self.db();
        let n = db.execute("DELETE FROM memory WHERE id = ?", [id])?;
        flush_deleted(&db)?;
        Ok(n > 0)
    }

    /// Removes everything, settings and set-aside damaged files included.
    pub fn wipe_all(&self) -> Result<()> {
        let db = self.db();
        db.execute_batch("BEGIN; DELETE FROM memory; DELETE FROM tasks; DELETE FROM actions; DELETE FROM settings; COMMIT; VACUUM;")?;
        flush_deleted(&db)?;
        let (Some(dir), Some(name)) = (self.path.parent(), self.path.file_name()) else { return Ok(()) };
        let prefix = format!("{}.corrupt-", name.to_string_lossy());
        let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
        for f in std::fs::read_dir(dir)?.flatten() {
            if f.file_name().to_string_lossy().starts_with(&prefix) { std::fs::remove_file(f.path())?; }
        }
        Ok(())
    }

    pub fn snapshot(&self) -> Result<MemorySnapshot> {
        let pairs = |k: &str| -> Result<Vec<(String, String)>> { Ok(self.list(k)?.into_iter().map(|i| (i.key, i.value)).collect()) };
        Ok(MemorySnapshot {
            aliases: pairs("alias")?,
            websites: pairs("website")?.into_iter().filter(|w| is_web_url(&w.1)).collect(),
            vocabulary: pairs("vocabulary")?.into_iter().map(|v| v.0).collect(),
            corrections: pairs("correction")?,
            workflows: pairs("workflow")?.into_iter().filter_map(|(k, v)| Some((k, parse_workflow(&v).ok()?))).collect(),
        })
    }

    /// Takes the action, not a description, so callers cannot leak private text into the log.
    pub fn log_action(&self, action: &Action, origin: Origin, status: StepStatus) -> Result<()> { self.log_step(&redacted(action), origin, status) }
    /// For a step that is no action on this PC. The label must not contain what was written or to whom.
    pub fn log_step(&self, label: &str, origin: Origin, status: StepStatus) -> Result<()> {
        let db = self.db();
        db.execute("INSERT INTO actions(at, label, status, origin) VALUES(?, ?, ?, ?)", params![now_ms(), label, name_of(status), name_of(origin)])?;
        db.execute("DELETE FROM actions WHERE id <= ?", [db.last_insert_rowid() - KEEP_ACTIONS])?;
        Ok(())
    }

    /// Newest first.
    pub fn actions(&self, limit: u32) -> Result<Vec<Entry>> {
        let db = self.db();
        let mut q = db.prepare_cached("SELECT at, label, status, origin FROM actions ORDER BY id DESC LIMIT ?")?;
        let rows = q.query_map([limit], |r| Ok(Entry { at: r.get(0)?, label: r.get(1)?, status: r.get(2)?, origin: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn clear_actions(&self) -> Result<()> {
        let db = self.db();
        db.execute("DELETE FROM actions", [])?;
        flush_deleted(&db)
    }

    /// What listening through a paid service cost today, after adding `more`. Survives a restart, so the daily limit does too.
    pub fn spent_today(&self, more: f64) -> Result<f64> {
        let db = self.db();
        if more > 0.0 { db.execute("INSERT INTO spent(day, dollars) VALUES(date('now', 'localtime'), ?1) ON CONFLICT(day) DO UPDATE SET dollars = dollars + ?1", [more])?; }
        Ok(db.query_row("SELECT TOTAL(dollars) FROM spent WHERE day = date('now', 'localtime')", [], |r| r.get(0))?)
    }

    /// Fields that are missing or no longer valid fall back to their defaults one by one.
    pub fn load_settings(&self) -> Result<Settings> {
        use rusqlite::OptionalExtension;
        let json: Option<String> = self.db().query_row("SELECT json FROM settings WHERE id = 1", [], |r| r.get(0)).optional()?;
        let mut merged = serde_json::to_value(Settings::default())?;
        if let Some(serde_json::Value::Object(saved)) = json.and_then(|j| serde_json::from_str(&j).ok()) {
            for (k, v) in saved {
                let old = std::mem::replace(&mut merged[&k], v);
                if serde_json::from_value::<Settings>(merged.clone()).is_err() { merged[&k] = old; }
            }
        }
        Ok(serde_json::from_value(merged)?)
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        self.db().execute("INSERT INTO settings(id, json) VALUES(1, ?1) ON CONFLICT(id) DO UPDATE SET json = ?1", [serde_json::to_string(s)?])?;
        Ok(())
    }
}

/// Deleted rows live on in the write-ahead log until it is truncated.
fn flush_deleted(db: &Connection) -> Result<()> {
    let busy: i64 = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
    anyhow::ensure!(busy == 0, "another program is using Skyjet's data, so deleted items may still be on disk; try again");
    Ok(())
}
