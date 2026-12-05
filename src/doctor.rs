use std::process::Command;

use anyhow::Result;
use cliclack::{intro, log, outro};

use crate::android::{self, lepton};
use crate::beat_saber::{self, bsmanager};
use crate::config::Config;
use crate::frame::{self, steam};
use crate::mirror::moonlight::MOONLIGHT;
use crate::phone::RUSTDESK;
use crate::utils::flatpak;
use crate::utils::host::{Host, Run};
use crate::wayvr;

/// @agent claude-opus-5-5
fn check(name: &str, ok: bool, hint: &str) -> Result<()> {
    if ok {
        log::success(name)?;
    } else {
        log::warning(format!("{name}: {hint}"))?;
    }
    Ok(())
}

/// @agent claude-opus-5-5
pub fn run(config: &Config) -> Result<()> {
    if frame::is_local() {
        return check_frame(config);
    }
    intro("Checking this PC and the Frame")?;
    let frame = config.frame();
    let reachable = frame.shell("true").succeeds();
    check("The Frame answers over SSH", reachable, "wake it, and check `frame` in ~/.config/frame-tools/config.toml")?;
    if reachable {
        let version = frame.shell(".local/bin/frame-tools --version").text().unwrap_or_default();
        let current = format!("frame-tools {}", env!("CARGO_PKG_VERSION"));
        check("frame-tools on the Frame matches this one", version.trim() == current, "run: frame-tools setup")?;
    }
    let country = Command::new("iw").args(["reg", "get"]).text().unwrap_or_default();
    check(
        "A Wi-Fi country is set, 6 GHz can work",
        !country.lines().any(|line| line.starts_with("country 00")),
        "set yours, e.g. sudo iw reg set DE",
    )?;
    let tailscale = Command::new("ip").args(["route", "show", "table", "52"]).text().unwrap_or_default();
    check(
        "Tailscale does not take the home network's route",
        !tailscale.lines().any(|line| line.starts_with("192.168.") || line.starts_with("10.")),
        "run: sudo tailscale set --accept-routes=false",
    )?;
    for pc in &config.pcs {
        let host = Host::new(&pc.host);
        for screen in &pc.screens {
            check(
                &format!("{} {} streams", pc.name, screen.output),
                host.is_active(&format!("frame-tools-sunshine@{}.service", screen.output)),
                &format!("run: frame-tools pc add {}", pc.host),
            )?;
        }
        if config.pcs.len() > 1 {
            check(
                &format!("{} shares its mouse", pc.name),
                host.is_active("lan-mouse.service"),
                &format!("run: frame-tools pc add {}", pc.host),
            )?;
        }
    }
    if reachable {
        frame::forward(&frame, &["doctor"])?;
    }
    outro("Done")?;
    Ok(())
}

/// @agent claude-opus-5-5
fn check_frame(config: &Config) -> Result<()> {
    check("Lepton is installed", lepton::stock().exists(), "install any Android title from Steam once")?;
    check("Steam's debug port answers", steam::evaluate("true").is_ok(), "start Steam; Developer Mode must be on")?;
    check("The APK inbox is watched", Host::Local.is_active("frame-tools-inbox.path"), "run: frame-tools setup")?;
    log::info(format!("{} Android apps keep their data", android::installed()?.len()))?;
    check("WayVR is installed", wayvr::appimage().exists(), "run: frame-tools mirror start")?;
    check(
        "Panels open by themselves when a PC or the phone turns on",
        [wayvr::UNIT, "frame-tools-mirror.service"]
            .iter()
            .all(|unit| Host::Local.systemctl(&["is-enabled", "--quiet", unit]).succeeds()),
        "run: frame-tools mirror start",
    )?;
    check("Moonlight is installed", flatpak::is_installed(MOONLIGHT), "run: frame-tools mirror start")?;
    if config.phone.is_some() {
        check("RustDesk is installed", flatpak::is_installed(RUSTDESK), "run: frame-tools phone pair")?;
    }
    check("Native Beat Saber is set up", beat_saber::is_native(), "run: frame-tools beat-saber install")?;
    check("BSManager is installed", bsmanager::is_installed(), "run: frame-tools beat-saber manage")?;
    Ok(())
}
