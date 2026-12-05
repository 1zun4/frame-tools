use std::env;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use clap::Subcommand;
use cliclack::{log, spinner};

use crate::config::Config;
use crate::frame;
use crate::mirror::moonlight::MOONLIGHT;
use crate::mirror::sources::{Source, sources};
use crate::utils::host::{Host, Run};
use crate::wayvr;
use crate::wayvr::ipc::Ipc;

pub mod arrange;
pub mod input;
pub mod moonlight;
pub mod openvr;
pub mod sources;

const ARRANGE: &str = "frame-tools-arrange.service";
const INPUT: &str = "frame-tools-input.service";
const FOLLOW: &str = "frame-tools-mirror.service";
const PHONE: [u32; 2] = [720, 1440];

/// @agent claude-opus-5-5
#[derive(Subcommand)]
pub enum Command {
    #[command(
        about = "Show every PC screen and the phone as panels on the Frame; they also open by themselves when turned on"
    )]
    Start,
    #[command(about = "Close the panels")]
    Stop,
    #[command(about = "List the open panels")]
    Status,
    #[command(about = "Show or hide the PC screens, like the screen button on the watch")]
    Toggle,
    #[command(about = "Move the PC monitors and the mouse crossings to where their panels sit in the Frame")]
    Arrange {
        #[arg(long, help = "Keep following the panels while they move")]
        watch: bool,
    },
    #[command(hide = true)]
    Layout {
        #[arg(long)]
        watch: bool,
    },
    #[command(hide = true)]
    Pair { host: String, pin: String },
    #[command(hide = true)]
    Run,
    #[command(hide = true)]
    Grab,
    #[command(hide = true)]
    Input,
}

/// @agent claude-opus-5-5
pub fn run(command: Command, config: &Config) -> Result<()> {
    if !frame::is_local() {
        return match command {
            Command::Start => {
                frame::forward(&config.frame(), &["mirror", "start"])?;
                install_pc_units(config)
            }
            Command::Stop => {
                let _ = Host::Local.systemctl(&["stop", ARRANGE, INPUT]).succeeds();
                frame::forward(&config.frame(), &["mirror", "stop"])
            }
            Command::Status => frame::forward(&config.frame(), &["mirror", "status"]),
            Command::Toggle => frame::forward(&config.frame(), &["mirror", "toggle"]),
            Command::Arrange { watch } => arrange::follow(config, watch),
            Command::Input => input::forward(config),
            Command::Layout { .. } | Command::Pair { .. } | Command::Run | Command::Grab => {
                bail!("this command only runs on the Frame")
            }
        };
    }
    match command {
        Command::Start => start(config),
        Command::Stop => stop(),
        Command::Status => status(config),
        Command::Toggle => toggle(config),
        Command::Arrange { .. } | Command::Input => bail!("run this on the PC, it drives the PC's monitors and input"),
        Command::Layout { watch } => arrange::print(config, watch),
        Command::Pair { host, pin } => moonlight::pair(&host, &pin),
        Command::Run => sources::follow(),
        Command::Grab => input::grab(),
    }
}

/// @agent claude-opus-5-5
fn install_pc_units(config: &Config) -> Result<()> {
    if config.pcs.is_empty() {
        return Ok(());
    }
    let binary = env::current_exe()?;
    for (unit, contents) in [
        (ARRANGE, include_str!("../../assets/systemd/frame-tools-arrange.service")),
        (INPUT, include_str!("../../assets/systemd/frame-tools-input.service")),
    ] {
        let _ = Host::Local.systemctl(&["stop", unit]).succeeds();
        Host::Local.install_unit(unit, &contents.replace("FRAME_TOOLS", &binary.to_string_lossy()))?;
        Host::Local.systemctl(&["enable", unit]).run()?;
        Host::Local.systemctl(&["restart", unit]).run()?;
    }
    log::info("Move a panel in the Frame and its monitor moves along on the PC")?;
    log::info("A mouse and keyboard plugged into the Frame drive the PCs")?;
    Ok(())
}

/// @agent claude-opus-5-5
pub struct Window {
    pub pc: String,
    pub output: String,
    pub overlay: String,
}

/// @agent claude-opus-5-5
fn sizes(config: &Config) -> Vec<[u32; 2]> {
    let mut used = vec![PHONE, wayvr::APP];
    for screen in config.pcs.iter().flat_map(|pc| &pc.screens) {
        let scale = (f64::from(wayvr::SCREEN[0]) / f64::from(screen.width))
            .min(f64::from(wayvr::SCREEN[1]) / f64::from(screen.height))
            .min(1.0);
        let fit = |value: u32| (f64::from(value) * scale).round() as u32;
        let mut size = [fit(screen.width), fit(screen.height)];
        while used.contains(&size) {
            size[1] -= 1;
        }
        used.push(size);
    }
    used.split_off(2)
}

/// @agent claude-opus-5-5
pub fn windows(config: &Config, ipc: &mut Ipc) -> Result<Vec<Window>> {
    let screens: Vec<_> = config.pcs.iter().flat_map(|pc| pc.screens.iter().map(move |screen| (pc, screen))).collect();
    let sizes: Vec<[u32; 2]> = sizes(config).into_iter().map(wayvr::decorated).collect();
    let open = ipc.windows()?;
    let mut overlays: Vec<Option<&String>> = sizes
        .iter()
        .map(|size| {
            let mut fitting = open.iter().filter(|(_, open)| open == size);
            match (fitting.next(), fitting.next()) {
                (Some((name, _)), None) => Some(name),
                _ => None,
            }
        })
        .collect();
    let restored = format!("wayvr/app/{}:{MOONLIGHT}", MOONLIGHT.len());
    let missing: Vec<usize> = (0..overlays.len()).filter(|&index| overlays[index].is_none()).collect();
    if let ([index], Some((name, _))) = (missing.as_slice(), open.iter().find(|(name, _)| *name == restored))
        && !overlays.contains(&Some(name))
    {
        ipc.resize(name, sizes[*index])?;
        overlays[*index] = Some(name);
    }
    Ok(screens
        .into_iter()
        .zip(overlays)
        .filter_map(|((pc, screen), overlay)| {
            Some(Window { pc: pc.name.clone(), output: screen.output.clone(), overlay: overlay?.clone() })
        })
        .collect())
}

/// @agent claude-opus-5-5
fn close(ipc: &mut Ipc) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let ours: Vec<u64> = ipc
            .processes()?
            .into_iter()
            .filter(|process| process.label.is_some())
            .map(|process| process.handle)
            .collect();
        if ours.is_empty() {
            return Ok(());
        }
        if Instant::now() > deadline {
            bail!("WayVR did not close the old panels");
        }
        for handle in ours {
            ipc.terminate(handle)?;
        }
        sleep(Duration::from_millis(500));
    }
}

/// @agent claude-opus-5-5
fn start(config: &Config) -> Result<()> {
    moonlight::install()?;
    Host::Local.install_unit(FOLLOW, include_str!("../../assets/systemd/frame-tools-mirror.service"))?;
    Host::Local.systemctl(&["enable", FOLLOW]).run()?;
    let _ = Host::Local.systemctl(&["stop", FOLLOW]).succeeds();
    let mut ipc = wayvr::start()?;
    close(&mut ipc)?;
    Host::Local.systemctl(&["restart", FOLLOW]).run()?;
    let expected =
        sources(config).iter().filter(|source| matches!(source, Source::Screen { .. }) && source.is_on()).count();
    if expected == 0 {
        log::info("No PC is on yet; its screens open by themselves once it is")?;
        return Ok(());
    }
    let spinner = spinner();
    spinner.start("Connecting to the PCs");
    let deadline = Instant::now() + Duration::from_secs(40);
    let mut open = windows(config, &mut ipc)?.len();
    while open < expected && Instant::now() < deadline {
        sleep(Duration::from_secs(1));
        open = windows(config, &mut ipc)?.len();
    }
    if open < expected {
        spinner.error(format!("{open} of {expected} PC screens are open, see: frame-tools mirror status"));
    } else {
        spinner.stop(format!("{expected} PC screens are open"));
    }
    Ok(())
}

/// @agent claude-opus-5-5
fn toggle(config: &Config) -> Result<()> {
    let mut ipc = Ipc::connect(Duration::ZERO)?;
    let windows = windows(config, &mut ipc)?;
    if windows.is_empty() {
        return Host::Local.systemctl(&["restart", FOLLOW]).run();
    }
    let visible = ipc.overlays(false)?;
    let show = !windows.iter().any(|window| visible.contains(&window.overlay));
    if show {
        ipc.summon()?;
    }
    for window in windows {
        ipc.set_visible(&window.overlay, show)?;
    }
    Ok(())
}

/// @agent claude-opus-5-5
fn stop() -> Result<()> {
    Host::Local.systemctl(&["stop", wayvr::UNIT]).run()?;
    log::success("Panels closed")?;
    Ok(())
}

/// @agent claude-opus-5-5
fn status(config: &Config) -> Result<()> {
    if !Host::Local.is_active(wayvr::UNIT) {
        println!("WayVR: stopped");
        return Ok(());
    }
    println!("WayVR: running");
    let mut ipc = Ipc::connect(Duration::from_secs(15))?;
    let windows = windows(config, &mut ipc)?;
    for label in ipc.processes()?.into_iter().filter_map(|process| process.label) {
        let shown =
            label == "phone" || windows.iter().any(|window| label == format!("{} {}", window.pc, window.output));
        println!("{label}: {}", if shown { "open" } else { "connecting" });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::sizes;
    use crate::config::{Config, Pc};
    use crate::pc::sunshine::Screen;

    #[test]
    fn every_screen_gets_its_own_window_size() {
        let screen = |width, height| Screen { output: String::new(), port: 0, width, height };
        let pc = Pc {
            name: "pc".to_owned(),
            host: "local".to_owned(),
            address: String::new(),
            screens: vec![screen(1920, 1080), screen(1920, 1080), screen(3840, 2160), screen(720, 1440)],
        };
        let config = Config { pcs: vec![pc], ..Config::default() };
        assert_eq!(sizes(&config), [[1920, 1080], [1920, 1079], [2560, 1440], [720, 1439]]);
    }
}
