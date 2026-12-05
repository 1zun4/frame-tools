use anyhow::Result;

use crate::utils::host::{Host, Run};

const UNIT: &str = "frame-tools-sound.service";

/// @agent claude-opus-5-5
pub fn install(host: &Host, frame_address: &str) -> Result<()> {
    let config = include_str!("../../assets/pipewire/frame-sound.conf").replace("FRAME_ADDRESS", frame_address);
    host.write(".config/frame-tools/frame-sound.conf", config.as_bytes())?;
    host.install_unit(UNIT, include_str!("../../assets/systemd/frame-tools-sound.service"))?;
    host.systemctl(&["enable", UNIT]).run()?;
    host.systemctl(&["restart", UNIT]).run()
}

/// @agent claude-opus-5-5
pub fn uninstall(host: &Host) -> Result<()> {
    host.systemctl(&["disable", "--now", UNIT]).run()?;
    host.command("rm", ["-f", ".config/frame-tools/frame-sound.conf"]).run()
}

/// @agent claude-opus-5-5
pub fn install_on_frame() -> Result<()> {
    let unit = "frame-tools-pc-sound.service";
    Host::Local.write(".config/frame-tools/pc-sound.conf", include_bytes!("../../assets/pipewire/pc-sound.conf"))?;
    Host::Local.install_unit(unit, include_str!("../../assets/systemd/frame-tools-pc-sound.service"))?;
    Host::Local.systemctl(&["enable", unit]).run()?;
    Host::Local.systemctl(&["restart", unit]).run()
}
