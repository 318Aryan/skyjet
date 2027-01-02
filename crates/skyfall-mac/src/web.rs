//! The browser extension is Windows only so far.
use crate::{NOT_YET, uia::Row};
use anyhow::{Result, bail};
use skyfall_core::Rect;
use std::{path::{Path, PathBuf}, time::Instant};

pub struct Web;
/// The page in front, read by the extension.
pub struct Front { pub rows: Vec<Row>, pub view: Rect }
pub type News = Box<dyn Fn() + Send + Sync>;
impl Web {
    pub fn browsers(&self) -> Vec<String> { vec![] }
    pub fn read(&self, _: i64) -> Option<Front> { None }
    pub fn follow(&self, _: Option<(i64, News)>) {}
    pub fn loaded(&self, _: i64, _: Instant) -> Option<u32> { None }
}
pub fn web() -> Web { Web }
pub fn is_host() -> bool { false }
pub fn host() -> Result<()> { no() }
pub fn show(_: &str) -> Result<()> { no() }
pub fn folder(data: &Path) -> PathBuf { data.join("browser-extension") }
pub fn allowed(_: &Path) -> bool { false }
pub fn allow(_: &Path) -> Result<()> { no() }
pub fn forbid(_: &Path) -> Result<()> { no() }
pub fn refresh(_: &Path) {}
fn no() -> Result<()> { bail!("the browser extension is {NOT_YET}") }
