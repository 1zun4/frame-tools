use std::env::consts::ARCH;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Args;
use cliclack::{intro, log, outro, spinner};

use crate::android::lepton::{apps, extractor};
use crate::android::{self, App};
use crate::config::Config;
use crate::pc::sound;
use crate::utils::host::{Host, Run, home};
use crate::utils::web::download;

pub mod steam;

const RELEASES: &str = "https://github.com/1zun4/frame-tools/releases/download";
const TARGET: &str = "aarch64-unknown-linux-gnu";
const OLD_FILES: [&str; 6] = [
    "lepton-add",
    "lepton-persist",
    "lepton-persist.gen.sh",
    "lepton-persist-overrides.sh",
    "cdp_eval.py",
    ".lepton-add.lock",
];
const INBOX_PATH: &str = include_str!("../../assets/systemd/frame-tools-inbox.path");
const INBOX_SERVICE: &str = include_str!("../../assets/systemd/frame-tools-inbox.service");

/// @agent claude-opus-5-5
#[derive(Args)]
pub struct SetupArgs {
    #[arg(long, help = "frame-tools build for aarch64 to install instead of the release")]
    binary: Option<PathBuf>,
}

/// @agent claude-opus-5-5
pub fn is_local() -> bool {
    ARCH == "aarch64"
        && fs::read_to_string("/etc/os-release").is_ok_and(|release| release.lines().any(|line| line == "ID=steamos"))
}

/// @agent claude-opus-5-5
pub fn binary() -> PathBuf {
    home().join(".local/bin/frame-tools")
}

/// @agent claude-opus-5-5
#[derive(Debug)]
pub struct Reported;

impl Display for Reported {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("the Frame reported the error above")
    }
}

impl Error for Reported {}

/// @agent claude-opus-5-5
pub fn forward<S: AsRef<str>>(frame: &Host, args: &[S]) -> Result<()> {
    let words = args.iter().map(AsRef::as_ref);
    let status = frame
        .terminal(&format!(".local/bin/frame-tools {}", shell_words::join(words)))
        .status()
        .context("could not start ssh")?;
    match status.code() {
        Some(0) => Ok(()),
        Some(127) => bail!("frame-tools is not installed on {frame}, run: frame-tools setup"),
        Some(255) => bail!("cannot reach {frame} over SSH, is it awake?"),
        _ => Err(Reported.into()),
    }
}

/// @agent claude-opus-5-5
pub fn setup(args: SetupArgs, config: &Config) -> Result<()> {
    if is_local() {
        return setup_on_frame();
    }
    let frame = config.frame();
    intro(format!("Setting up {frame}"))?;
    let binary = match args.binary {
        Some(binary) => binary,
        None => download_release()?,
    };
    log::step(format!("Installing {} on the Frame", binary.display()))?;
    frame.upload(&binary, ".local/bin/frame-tools")?;
    frame.command("chmod", ["755", ".local/bin/frame-tools"]).run()?;
    forward(&frame, &["setup"])?;
    outro("The Frame is set up")?;
    Ok(())
}

/// @agent claude-opus-5-5
fn download_release() -> Result<PathBuf> {
    release_asset(&format!("frame-tools-{TARGET}")).context(
        "no release build for the Frame, build one with `cross build --release --target aarch64-unknown-linux-gnu` and pass it with --binary",
    )
}

/// @agent claude-opus-5-5
pub fn release_asset(name: &str) -> Result<PathBuf> {
    let version = env!("CARGO_PKG_VERSION");
    let path = home().join(format!(".cache/frame-tools/{version}/{name}"));
    if !path.exists() {
        fs::create_dir_all(path.parent().expect("cache path has a parent"))?;
        let spinner = spinner();
        spinner.start(format!("Downloading {name} of frame-tools {version}"));
        download(&format!("{RELEASES}/v{version}/{name}"), &path)?;
        spinner.stop("Downloaded");
    }
    Ok(path)
}

/// @agent claude-opus-5-5
fn setup_on_frame() -> Result<()> {
    fs::create_dir_all(apps().join("inbox"))?;
    fs::create_dir_all(steam::devkit_games())?;
    let _ = Host::Local.systemctl(&["disable", "--now", "lepton-inbox.path"]).succeeds();
    for unit in ["lepton-inbox.path", "lepton-inbox.service"] {
        let _ = fs::remove_file(home().join(".config/systemd/user").join(unit));
    }
    Host::Local.install_unit("frame-tools-inbox.path", INBOX_PATH)?;
    Host::Local.install_unit("frame-tools-inbox.service", INBOX_SERVICE)?;
    Host::Local.systemctl(&["enable", "--now", "frame-tools-inbox.path"]).run()?;
    log::success("APK inbox is watched")?;
    sound::install_on_frame()?;
    log::success("Sound from the PCs' Steam Frame output plays here")?;

    take_over_apps()?;
    for file in OLD_FILES {
        let _ = fs::remove_file(apps().join(file));
    }
    Ok(())
}

/// @agent claude-opus-5-5
fn take_over_apps() -> Result<()> {
    let Ok(entries) = fs::read_dir(apps()) else {
        return Ok(());
    };
    let mut pending = Vec::new();
    for entry in entries {
        let dir = entry?.path();
        if let Some(apk) = android::apk_in(&dir)
            && !dir.join("app.json").exists()
        {
            pending.push((dir, apk));
        }
    }
    if pending.is_empty() {
        return Ok(());
    }
    steam::wait(Duration::from_secs(120))?;
    for (dir, apk) in pending {
        let id = dir.file_name().expect("app dir has a name").to_string_lossy().into_owned();
        let package = Command::new(extractor()).arg("--print-app-id").arg(&apk).text()?.trim().to_owned();
        let Some(shortcut) = steam::find_shortcut(&id)? else {
            log::warning(format!("{id} has no Steam shortcut, add it again with: frame-tools android add"))?;
            continue;
        };
        steam::set_launch_options(shortcut.appid, &android::launch_options())?;
        App { id, name: shortcut.name.clone(), package, appid: shortcut.appid }.save()?;
        log::success(format!("Took over {}", shortcut.name))?;
    }
    Ok(())
}
