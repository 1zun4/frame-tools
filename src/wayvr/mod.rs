use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use cliclack::log;

use crate::utils::host::{Host, Run, home};
use crate::utils::web::download;
use crate::wayvr::ipc::Ipc;

pub mod ipc;
pub mod state;
pub mod watch;

pub const VERSION: &str = "v26.12.0";
pub const UNIT: &str = "frame-tools-wayvr.service";
pub const SCREEN: [u32; 2] = [2560, 1440];
pub const APP: [u32; 2] = [1280, 800];
const DECORATION: [u32; 2] = [10, 58];

/// @agent claude-opus-5-5
pub fn decorated(size: [u32; 2]) -> [u32; 2] {
    [size[0] + DECORATION[0], size[1] + DECORATION[1]]
}

/// @agent claude-opus-5-5
pub fn appimage() -> PathBuf {
    home().join("Applications/WayVR.AppImage")
}

/// @agent claude-opus-5-5
fn install() -> Result<()> {
    let appimage = appimage();
    if !appimage.exists() {
        log::step("Downloading WayVR")?;
        fs::create_dir_all(appimage.parent().expect("WayVR path has a parent"))?;
        let part = appimage.with_extension("part");
        download(
            &format!("https://github.com/wayvr-org/wayvr/releases/download/{VERSION}/WayVR-{VERSION}-aarch64.AppImage"),
            &part,
        )?;
        fs::set_permissions(&part, fs::Permissions::from_mode(0o755))?;
        fs::rename(&part, &appimage)?;
    }
    Host::Local.install_unit(UNIT, include_str!("../../assets/systemd/frame-tools-wayvr.service"))?;
    Host::Local.systemctl(&["enable", UNIT]).run()
}

/// @agent claude-opus-5-5
pub fn start() -> Result<Ipc> {
    install()?;
    let layout = watch::layout()?;
    let watch_changed = fs::read_to_string(watch::path()).ok().as_deref() != Some(layout.as_str());
    let phone_changed = state::read().is_some_and(|mut saved| state::place_phone(&mut saved));
    if watch_changed || phone_changed {
        if Host::Local.is_active(UNIT) {
            log::step("Restarting WayVR for the frame-tools watch and phone panel")?;
            Host::Local.systemctl(&["stop", UNIT]).run()?;
        }
        if watch_changed {
            fs::create_dir_all(watch::path().parent().expect("watch layout has a folder"))?;
            fs::write(watch::path(), layout)?;
        }
        if let Some(mut saved) = state::read()
            && state::place_phone(&mut saved)
        {
            state::write(&saved)?;
        }
    }
    Host::Local.systemctl(&["start", UNIT]).run()?;
    Ipc::connect(Duration::from_secs(15))
}

/// @agent claude-opus-5-5
pub fn open(argv: &[String]) -> Result<()> {
    let mut ipc = start()?;
    ipc.summon()?;
    ipc.launch(None, argv, APP)
}
