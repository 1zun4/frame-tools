use std::env;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use clap::Subcommand;
use cliclack::{log, spinner};

use crate::config::Config;
use crate::frame;
use crate::mirror::sources::{Source, app_id, sources};
use crate::utils::host::{Host, Run};
use crate::wayvr;
use crate::wayvr::ipc::Ipc;

pub mod input;
pub mod moonlight;
pub mod sources;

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
                install_input()
            }
            Command::Stop => {
                let _ = Host::Local.systemctl(&["stop", INPUT]).succeeds();
                frame::forward(&config.frame(), &["mirror", "stop"])
            }
            Command::Status => frame::forward(&config.frame(), &["mirror", "status"]),
            Command::Toggle => frame::forward(&config.frame(), &["mirror", "toggle"]),
            Command::Input => input::forward(config),
            Command::Pair { .. } | Command::Run | Command::Grab => {
                bail!("this command only runs on the Frame")
            }
        };
    }
    match command {
        Command::Start => start(config),
        Command::Stop => stop(),
        Command::Status => status(config),
        Command::Toggle => toggle(config),
        Command::Input => bail!("run this on the PC, it drives the PC's input"),
        Command::Pair { host, pin } => moonlight::pair(&host, &pin),
        Command::Run => sources::follow(),
        Command::Grab => input::grab(),
    }
}

/// @agent claude-opus-5-5
fn install_input() -> Result<()> {
    let unit = include_str!("../../assets/systemd/frame-tools-input.service")
        .replace("FRAME_TOOLS", &env::current_exe()?.to_string_lossy());
    let _ = Host::Local.systemctl(&["stop", INPUT]).succeeds();
    Host::Local.install_unit(INPUT, &unit)?;
    Host::Local.systemctl(&["enable", INPUT]).run()?;
    Host::Local.systemctl(&["restart", INPUT]).run()?;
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
pub fn sizes(config: &Config) -> Vec<[u32; 2]> {
    config
        .pcs
        .iter()
        .flat_map(|pc| &pc.screens)
        .map(|screen| {
            let scale = (f64::from(wayvr::SCREEN[0]) / f64::from(screen.width))
                .min(f64::from(wayvr::SCREEN[1]) / f64::from(screen.height))
                .min(1.0);
            let fit = |value: u32| (f64::from(value) * scale).round() as u32;
            [fit(screen.width), fit(screen.height)]
        })
        .collect()
}

/// @agent claude-opus-5-5
pub fn windows(config: &Config, ipc: &mut Ipc) -> Result<Vec<Window>> {
    let open = ipc.overlays(true)?;
    Ok(config
        .pcs
        .iter()
        .flat_map(|pc| pc.screens.iter().map(move |screen| (pc, screen)))
        .filter_map(|(pc, screen)| {
            let overlay = overlay_name(&app_id(pc, screen));
            open.contains(&overlay).then(|| Window { pc: pc.name.clone(), output: screen.output.clone(), overlay })
        })
        .collect())
}

/// @agent claude-opus-5-5
pub fn overlay_name(app_id: &str) -> String {
    format!("wayvr/app/{}:{app_id}", app_id.len())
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
