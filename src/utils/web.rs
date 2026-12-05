use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::utils::host::Run;

/// @agent claude-opus-5-5
pub fn fetch(url: &str) -> Result<String> {
    Command::new("curl").args(["-fsSL", url]).text()
}

/// @agent claude-opus-5-5
pub fn download(url: &str, path: &Path) -> Result<()> {
    Command::new("curl").args(["-fsSL", "-o"]).arg(path).arg(url).run()
}

/// @agent claude-opus-5-5
#[derive(Deserialize)]
pub struct Release {
    pub tag_name: String,
    pub assets: Vec<Asset>,
}

/// @agent claude-opus-5-5
#[derive(Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
}

impl Release {
    pub fn latest(repository: &str) -> Result<Self> {
        let url = format!("https://api.github.com/repos/{repository}/releases/latest");
        Ok(serde_json::from_str(&fetch(&url)?)?)
    }

    pub fn url(&self, name: &str) -> Result<&str> {
        self.assets
            .iter()
            .find(|asset| asset.name == name)
            .map(|asset| asset.browser_download_url.as_str())
            .with_context(|| format!("release {} has no {name}", self.tag_name))
    }
}
