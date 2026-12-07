use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use cliclack::log;

use crate::beat_saber::bs_arm64::RELEASE_FILE;
use crate::beat_saber::lock::Lock;
use crate::config::Config;
use crate::frame::{self, steam};
use crate::utils::files::newest;
use crate::utils::host::{Run, home};
use crate::wayvr;

mod bs_arm64;
pub mod bsmanager;
mod lock;
mod pc;
mod yoga;

const PROTON: &str = ".local/share/Steam/steamapps/common/Proton 11.0 (ARM64)";
const STEAM_COPY: &str = ".local/share/Steam/steamapps/common/Beat Saber";
const INSTANCES: &str = ".local/share/BSManager/BSInstances";
const PREFIX: &str = ".local/share/BSManager/SharedContent/compatdata";
const STEAM_PREFIX: &str = ".local/share/Steam/steamapps/compatdata/620980";
const LOCAL_LOW: &str = "pfx/drive_c/users/steamuser/AppData/LocalLow/Hyperbolic Magnetism/Beat Saber";

/// @agent claude-opus-5-5
#[derive(Subcommand)]
pub enum Command {
    #[command(about = "Run your Beat Saber with its mods natively on the Frame, started from Steam's Beat Saber")]
    Install,
    #[command(about = "Show whether the native copy is ready")]
    Status,
    #[command(about = "Open BSManager in the Frame to add mods, maps, sabers and playlists")]
    Manage,
    #[command(
        about = "Play the Frame's Beat Saber with its mods, maps and scores on this PC, streamed to the Frame by Steam"
    )]
    Pc,
    #[command(hide = true)]
    Launch {
        instance: PathBuf,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<OsString>,
    },
}

/// @agent claude-opus-5-5
pub fn run(command: Command, config: &Config) -> Result<()> {
    if !frame::is_local() {
        let frame = config.frame();
        let action = match command {
            Command::Pc => return pc::install(config),
            Command::Launch { instance, command } => return pc::launch(&instance, &command),
            Command::Install => "install",
            Command::Status => "status",
            Command::Manage => "manage",
        };
        if action != "status" {
            bsmanager::upload(&frame, action == "install")?;
        }
        return frame::forward(&frame, &["beat-saber", action]);
    }
    match command {
        Command::Install => install(),
        Command::Status => {
            let instance = instance()?;
            bs_arm64::command(&bs_arm64::script(&instance)?, &["status", &instance.to_string_lossy()]).run()
        }
        Command::Manage => {
            let appimage = bsmanager::install()?;
            wayvr::open(&[appimage.to_string_lossy().into_owned()])?;
            log::success("BSManager is open in the Frame")?;
            Ok(())
        }
        Command::Pc => bail!("run this on the PC that should run Beat Saber"),
        Command::Launch { instance, .. } => {
            match yoga::replace_x64(&instance) {
                Ok(true) => log::info("yoga.dll is now the ARM64 build")?,
                Ok(false) => {}
                Err(error) => log::warning(format!("yoga.dll stays x64, BeatLeader's menus break: {error:#}"))?,
            }
            let lock = Lock::take(&instance)?;
            let status = lock.hold(&mut bs_arm64::command(
                &bs_arm64::script(&instance)?,
                &["launch", &instance.to_string_lossy()],
            ))?;
            drop(lock);
            process::exit(status.code().unwrap_or(1))
        }
    }
}

/// @agent claude-opus-5-5
fn version(game: &Path) -> Result<String> {
    let text = fs::read_to_string(game.join("BeatSaberVersion.txt"))
        .with_context(|| format!("{} holds no Beat Saber", game.display()))?;
    Ok(text.trim().split('_').next().unwrap_or_default().to_owned())
}

/// @agent claude-opus-5-5
fn instance() -> Result<PathBuf> {
    Ok(home().join(INSTANCES).join(version(&home().join(STEAM_COPY))?))
}

/// @agent claude-opus-5-5
pub fn is_native() -> bool {
    instance().and_then(|instance| bs_arm64::script(&instance)).is_ok()
}

/// @agent claude-opus-5-5
fn copy_player_data(prefix: &Path) -> Result<()> {
    let target = prefix.join(LOCAL_LOW);
    fs::create_dir_all(&target)?;
    for file in ["PlayerData.dat", "settings.ini", "LocalLeaderboards.dat", "LocalDailyLeaderboards.dat"] {
        let candidates = [home().join(STEAM_PREFIX).join(LOCAL_LOW).join(file), target.join(file)];
        if let Some(source) = newest(&candidates)
            && *source != target.join(file)
        {
            fs::copy(source, target.join(file))?;
            log::info(format!("Took {file} from the Steam copy"))?;
        }
    }
    Ok(())
}

/// @agent claude-opus-5-5
fn install() -> Result<()> {
    let steam_copy = home().join(STEAM_COPY);
    let version = version(&steam_copy)?;
    let instance = home().join(INSTANCES).join(&version);
    let release = bs_arm64::download()?;
    let script = release.dir.join("bs-arm64.sh");

    if !instance.join("Beat Saber.exe").exists() {
        log::step(format!("Copying Beat Saber {version} with its mods to {}", instance.display()))?;
        fs::create_dir_all(instance.parent().expect("instance has a parent"))?;
        process::Command::new("cp").arg("-a").arg("--reflink=auto").arg(&steam_copy).arg(&instance).run()?;
        if instance.join(".bs-arm64/installed").exists() {
            bs_arm64::command(&script, &["uninstall", &instance.to_string_lossy()]).run()?;
        }
    }

    log::step(format!("Installing the ARM64 engine, bs-arm64 {}", release.tag))?;
    bs_arm64::command(&script, &["install", &instance.to_string_lossy()]).run()?;
    fs::write(instance.join(RELEASE_FILE), serde_json::to_string(&release)?)?;
    copy_player_data(&home().join(PREFIX))?;

    let state = bs_arm64::status(&script, &instance)?;
    if state["ready"] != true {
        bail!("bs-arm64 says the copy is not ready: {state}");
    }
    log::success(format!(
        "Beat Saber {version} runs natively, mods {}",
        if state["mods"] == true { "on" } else { "off" }
    ))?;

    bsmanager::install()?;
    steam::wait(Duration::from_secs(120))?;
    steam::remove_shortcut_named("Beat Saber (ARM64)")?;
    let options = format!(
        "{} beat-saber launch {} %command%",
        shell_words::quote(&frame::binary().to_string_lossy()),
        shell_words::quote(&instance.to_string_lossy())
    );
    steam::set_launch_options(620980, &options)?;
    log::success("Beat Saber in the Steam library now starts the native copy")?;
    log::info("Add mods and maps with: frame-tools beat-saber manage")?;
    Ok(())
}
