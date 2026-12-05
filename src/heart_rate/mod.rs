use std::time::Duration;

use anyhow::{Result, bail};
use clap::Subcommand;
use cliclack::log;
use miband_heart_rate::{CancellationToken, Link, SCAN_TIMEOUT, Target, Update, adapter, discover, run as read};
use tokio::runtime::Builder;
use tokio::time::sleep;

use crate::config::Config;
use crate::frame;
use crate::utils::host::{Host, Run};
use crate::wayvr;
use crate::wayvr::watch::Watch;

const UNIT: &str = "frame-tools-heart-rate.service";

/// @agent claude-opus-5-5
#[derive(Subcommand)]
pub enum Command {
    #[command(about = "Show the heart rate of a Bluetooth band, like a Mi Band, on the WayVR watch")]
    Start,
    #[command(about = "Stop showing the heart rate")]
    Stop,
    #[command(about = "Show which band the Frame reads and what happened lately")]
    Status,
    #[command(hide = true)]
    Run,
}

/// @agent claude-opus-5-5
pub fn run(command: Command, config: &Config) -> Result<()> {
    if !frame::is_local() {
        let action = match command {
            Command::Start => "start",
            Command::Stop => "stop",
            Command::Status => "status",
            Command::Run => bail!("this command only runs on the Frame"),
        };
        return frame::forward(&config.frame(), &["heart-rate", action]);
    }
    match command {
        Command::Start => start(),
        Command::Stop => {
            Host::Local.systemctl(&["disable", "--now", UNIT]).run()?;
            let _ = show(&mut Watch::default(), None);
            log::success("The watch no longer shows the heart rate")?;
            Ok(())
        }
        Command::Status => {
            let _ = Host::Local.systemctl(&["status", "--no-pager", "--lines", "5", UNIT]).status();
            Ok(())
        }
        Command::Run => read_forever(),
    }
}

/// @agent claude-opus-5-5
fn start() -> Result<()> {
    Host::Local.install_unit(UNIT, include_str!("../../assets/systemd/frame-tools-heart-rate.service"))?;
    Host::Local.systemctl(&["enable", UNIT]).run()?;
    wayvr::start()?;
    Host::Local.systemctl(&["start", UNIT]).run()?;
    log::success("Turn on heart rate broadcast on the band; the WayVR watch then shows it")?;
    Ok(())
}

/// @agent claude-opus-5-5
fn show(watch: &mut Watch, bpm: Option<Option<u16>>) -> Result<()> {
    let text = bpm.map(|bpm| bpm.map_or_else(|| "--".to_owned(), |bpm| bpm.to_string()));
    watch.show("heart_rate_root", "heart_rate", text.as_deref())
}

/// @agent claude-opus-5-5
fn read_forever() -> Result<()> {
    Builder::new_multi_thread().enable_all().build()?.block_on(async {
        let adapter = adapter().await?;
        let mut watch = Watch::default();
        let _ = show(&mut watch, None);
        let band = loop {
            if let Some(found) = discover(&adapter, SCAN_TIMEOUT).await?.into_iter().next() {
                break found;
            }
            sleep(Duration::from_secs(10)).await;
        };
        println!("Reading the heart rate of {}", band.label());
        let mut shown = None;
        read(adapter, Target::from(band), CancellationToken::new(), |update| {
            let bpm = match update {
                Update::Reading { bpm, .. } => Some(Some(bpm)),
                Update::Link(Link::Streaming) => return,
                Update::Link(Link::Searching) => Some(None),
                Update::Link(link) => {
                    println!("{link:?}");
                    None
                }
            };
            if shown != Some(bpm) && show(&mut watch, bpm).is_ok() {
                shown = Some(bpm);
            }
        })
        .await;
        Ok(())
    })
}
