use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use cliclack::log;
use serde_json::json;

use crate::beat_saber::PROTON;
use crate::utils::files::edit_json;
use crate::utils::host::{Host, Run, home};
use crate::utils::web::{self, Release, fetch};

const APPIMAGE: &str = "Applications/BSManager.AppImage";
const DOWNLOAD: &str = ".cache/frame-tools/bs-manager";

/// @agent claude-opus-5-5
pub fn is_installed() -> bool {
    home().join(APPIMAGE).exists()
}

/// @agent claude-opus-5-5
fn download(release: &Release, dir: &Path) -> Result<()> {
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir)?;
    log::step(format!("Downloading BSManager {}", release.tag_name))?;
    for asset in release.assets.iter().filter(|asset| {
        asset.name.ends_with("-arm64.AppImage") || asset.name == "install.sh" || asset.name == "SHA256SUMS"
    }) {
        web::download(&asset.browser_download_url, &dir.join(&asset.name))?;
    }
    Command::new("sha256sum")
        .args(["-c", "--quiet", "SHA256SUMS"])
        .current_dir(dir)
        .run()
        .context("the BSManager download does not match its checksums")
}

/// @agent claude-opus-5-5
pub fn upload(frame: &Host, update: bool) -> Result<()> {
    let installed = frame.command("sha256sum", [APPIMAGE]).text().ok();
    if installed.is_some() && !update {
        return Ok(());
    }
    let release = Release::latest("DaVarga/bs-manager")?;
    let sums = fetch(release.url("SHA256SUMS")?)?;
    let latest = sums
        .lines()
        .find(|line| line.ends_with("-arm64.AppImage"))
        .and_then(|line| line.split_whitespace().next())
        .with_context(|| format!("BSManager {} has no ARM64 AppImage", release.tag_name))?;
    if installed.is_some_and(|sum| sum.starts_with(latest)) {
        return Ok(());
    }
    let dir = home().join(DOWNLOAD);
    download(&release, &dir)?;
    log::step("Copying BSManager to the Frame")?;
    frame.upload(&dir, ".cache/frame-tools/")?;
    fs::remove_dir_all(&dir)?;
    Ok(())
}

/// @agent claude-opus-5-5
pub fn install() -> Result<PathBuf> {
    let appimage = home().join(APPIMAGE);
    let dir = home().join(DOWNLOAD);
    if !dir.join("install.sh").exists() {
        if appimage.exists() {
            return Ok(appimage);
        }
        download(&Release::latest("DaVarga/bs-manager")?, &dir)?;
    }
    let file = fs::read_dir(&dir)?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.to_string_lossy().ends_with("-arm64.AppImage"))
        .context("the BSManager download has no AppImage")?;
    log::step("Installing BSManager")?;
    Command::new("bash").arg(dir.join("install.sh")).arg("--appimage").arg(&file).run()?;
    fs::remove_dir_all(&dir)?;
    edit_json(&home().join(".config/bs-manager/config.json"), |config| {
        config["installation-folder"] = json!(home().join(".local/share"));
        config["proton-folder"] = json!(home().join(PROTON));
    })?;
    Ok(appimage)
}
