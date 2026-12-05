use std::process::Command;

use anyhow::Result;
use cliclack::log;

use crate::utils::host::Run;

/// @agent claude-opus-5-5
pub fn is_installed(app: &str) -> bool {
    Command::new("flatpak").args(["info", "--user", app]).succeeds()
}

/// @agent claude-opus-5-5
pub fn install(app: &str, name: &str) -> Result<()> {
    if is_installed(app) {
        return Ok(());
    }
    log::step(format!("Installing {name}"))?;
    Command::new("flatpak").args(["install", "--user", "-y", "--noninteractive", "flathub", app]).run()
}

/// @agent claude-opus-5-5
pub fn command_line(app: &[String]) -> Vec<String> {
    ["flatpak", "run", "--socket=wayland", "--die-with-parent"]
        .into_iter()
        .map(str::to_owned)
        .chain(app.iter().cloned())
        .collect()
}
