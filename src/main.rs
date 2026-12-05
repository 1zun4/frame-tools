use std::io::stdout;
use std::process::ExitCode;

use anyhow::Result;
use clap::{CommandFactory, Parser, Subcommand};
use clap_complete::{Shell, generate};
use cliclack::outro_cancel;

use crate::config::Config;
use crate::frame::{Reported, SetupArgs};
use crate::link::LinkArgs;

mod android;
mod beat_saber;
mod config;
mod doctor;
mod frame;
mod heart_rate;
mod link;
mod mirror;
mod pc;
mod phone;
mod utils;
mod wayvr;

/// @agent claude-opus-5-5
#[derive(Parser)]
#[command(version, about = "Set up a Steam Frame and the PCs around it", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// @agent claude-opus-5-5
#[derive(Subcommand)]
enum Command {
    #[command(about = "Install frame-tools on the Frame and take over apps added before")]
    Setup(SetupArgs),
    #[command(
        about = "Connect this PC to the Frame over the fastest link: 6 GHz adapter, 5 GHz hotspot or home network"
    )]
    Link(LinkArgs),
    #[command(subcommand, about = "Android apps that keep their data and logins")]
    Android(android::Command),
    #[command(subcommand, about = "PCs whose monitors show on the Frame")]
    Pc(pc::Command),
    #[command(subcommand, about = "The phone, shown on the Frame next to the PC screens")]
    Phone(phone::Command),
    #[command(subcommand, about = "Screen panels in the Frame you can place and use")]
    Mirror(mirror::Command),
    #[command(subcommand, about = "Modded Beat Saber running natively on the Frame")]
    BeatSaber(beat_saber::Command),
    #[command(subcommand, about = "Your heart rate from a Bluetooth band, live on the WayVR watch")]
    HeartRate(heart_rate::Command),
    #[command(about = "Check the Frame, the link and the PCs, and say how to fix what is off")]
    Doctor,
    #[command(about = "Print shell completions")]
    Completions { shell: Shell },
}

/// @agent claude-opus-5-5
fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.is::<Reported>() => ExitCode::FAILURE,
        Err(error) => {
            let _ = outro_cancel(format!("{error:#}"));
            ExitCode::FAILURE
        }
    }
}

/// @agent claude-opus-5-5
fn run(cli: Cli) -> Result<()> {
    let mut config = Config::load()?;
    match cli.command {
        Command::Setup(args) => frame::setup(args, &config),
        Command::Link(args) => link::link(args, &mut config),
        Command::Android(command) => android::run(command, &config),
        Command::Pc(command) => pc::run(command, &mut config),
        Command::Phone(command) => phone::run(command, &mut config),
        Command::Mirror(command) => mirror::run(command, &config),
        Command::BeatSaber(command) => beat_saber::run(command, &config),
        Command::HeartRate(command) => heart_rate::run(command, &config),
        Command::Doctor => doctor::run(&config),
        Command::Completions { shell } => {
            generate(shell, &mut Cli::command(), "frame-tools", &mut stdout());
            Ok(())
        }
    }
}
