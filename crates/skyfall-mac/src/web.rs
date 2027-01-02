//! The browser extension is Windows only so far.
use crate::NOT_YET;
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};

pub struct Web;
impl Web { pub fn browsers(&self) -> Vec<String> { vec![] } }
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
