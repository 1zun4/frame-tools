use std::path::Path;
use std::process::Command;

use anyhow::Result;

use crate::utils::host::Run;

/// @agent claude-opus-5-5
pub fn fetch(url: &str) -> Result<String> {
    Command::new("curl").args(["-fsSL", url]).text()
}

/// @agent claude-opus-5-5
pub fn download(url: &str, path: &Path) -> Result<()> {
    Command::new("curl").args(["-fsSL", "-o"]).arg(path).arg(url).run()
}
