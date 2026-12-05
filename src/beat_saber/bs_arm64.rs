use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use cliclack::log;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::beat_saber::{PREFIX, PROTON};
use crate::utils::host::{Run, home};
use crate::utils::web::{self, Release, fetch};

const RELEASES: &str = ".local/share/BSManager/cache/bs-arm64";
pub const RELEASE_FILE: &str = ".bs-arm64/bsm-release.json";

/// @agent claude-opus-5-5
#[derive(Deserialize)]
struct Manifest {
    #[serde(rename = "protonVersions")]
    proton_versions: BTreeMap<String, Artifact>,
}

/// @agent claude-opus-5-5
#[derive(Deserialize)]
struct Artifact {
    artifact: String,
}

/// @agent claude-opus-5-5
#[derive(Serialize, Deserialize)]
pub struct InstalledRelease {
    pub tag: String,
    pub dir: PathBuf,
}

/// @agent claude-opus-5-5
pub fn script(instance: &Path) -> Result<PathBuf> {
    let text = fs::read_to_string(instance.join(RELEASE_FILE))
        .with_context(|| format!("{} is not native yet, run: frame-tools beat-saber install", instance.display()))?;
    let release: InstalledRelease = serde_json::from_str(&text)?;
    let script = release.dir.join("bs-arm64.sh");
    ensure!(script.exists(), "bs-arm64 {} is gone, run: frame-tools beat-saber install", release.tag);
    Ok(script)
}

/// @agent claude-opus-5-5
pub fn command(script: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(script);
    command.current_dir(script.parent().expect("bs-arm64.sh has a folder")).args(args);
    command.arg("--prefix").arg(home().join(PREFIX)).arg("--proton").arg(home().join(PROTON));
    command
}

/// @agent claude-opus-5-5
pub fn download() -> Result<InstalledRelease> {
    let proton = fs::read_to_string(home().join(PROTON).join("version"))
        .context("Proton 11.0 (ARM64) is not installed; install it from the Steam library (Tools)")?;
    let build = proton.split_whitespace().nth(1).unwrap_or_default();
    let release = Release::latest("DaVarga/bs-arm64")?;
    let manifest: Manifest = serde_json::from_str(&fetch(release.url("bs-arm64-manifest.json")?)?)?;
    let artifact = manifest
        .proton_versions
        .iter()
        .find(|(tag, _)| build == *tag || build.starts_with(&format!("{tag}-")))
        .map(|(_, entry)| entry.artifact.as_str())
        .with_context(|| format!("bs-arm64 {} has no build for {build}", release.tag_name))?;
    let releases = home().join(RELEASES);
    let dir = releases.join(artifact.trim_end_matches(".tar.gz"));
    if !dir.join("bs-arm64.sh").exists() {
        log::step(format!("Downloading {artifact}"))?;
        fs::create_dir_all(&releases)?;
        let tarball = releases.join(artifact);
        web::download(release.url(artifact)?, &tarball)?;
        let expected = fetch(release.url(&format!("{artifact}.sha256"))?)?;
        let actual = Command::new("sha256sum").arg(&tarball).text()?;
        if actual.split_whitespace().next() != expected.split_whitespace().next() {
            fs::remove_file(&tarball)?;
            bail!("{artifact} does not match its checksum");
        }
        Command::new("tar").arg("-xzf").arg(&tarball).arg("-C").arg(&releases).run()?;
        fs::remove_file(&tarball)?;
        ensure!(dir.join("bs-arm64.sh").exists(), "{artifact} has no bs-arm64.sh");
    }
    Ok(InstalledRelease { tag: release.tag_name, dir })
}

/// @agent claude-opus-5-5
pub fn status(script: &Path, instance: &Path) -> Result<Value> {
    let output = command(script, &["status", &instance.to_string_lossy(), "--json"]).text()?;
    output
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| line["type"] == "result")
        .context("bs-arm64 printed no status")
}
