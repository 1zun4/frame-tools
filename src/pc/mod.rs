use std::thread::scope;

use anyhow::{Context, Result};
use clap::Subcommand;
use cliclack::{intro, log, outro, spinner};

use crate::config::{Config, Pc};
use crate::frame;
use crate::link;
use crate::pc::sunshine::Screen;
use crate::utils::host::{Host, Run, secret};

pub mod lan_mouse;
pub mod monitors;
pub mod sound;
pub mod steam;
pub mod sunshine;

const PACKAGES: [(&str, &str); 5] = [
    ("sunshine", "sunshine"),
    ("lan-mouse", "lan-mouse"),
    ("kscreen-doctor", "libkscreen"),
    ("openssl", "openssl"),
    ("curl", "curl"),
];

/// @agent claude-opus-5-5
#[derive(Subcommand)]
pub enum Command {
    #[command(about = "Stream a PC's monitors to the Frame and share the mouse with the other PCs")]
    Add {
        #[arg(default_value = "local", help = "SSH target of the PC, or local for this one")]
        host: String,
        #[arg(long, help = "Name on the Frame, defaults to the PC's hostname")]
        name: Option<String>,
        #[arg(long, value_name = "PC", conflicts_with = "right_of", help = "Place it left of this PC")]
        left_of: Option<String>,
        #[arg(long, value_name = "PC", help = "Place it right of this PC")]
        right_of: Option<String>,
    },
    #[command(about = "Stop streaming a PC")]
    Remove {
        #[arg(help = "Name from frame-tools pc list")]
        name: String,
    },
    #[command(about = "List the PCs from left to right with their screens")]
    List,
}

/// @agent claude-opus-5-5
pub fn run(command: Command, config: &mut Config) -> Result<()> {
    match command {
        Command::Add { host, name, left_of, right_of } => add(config, &host, name, left_of, right_of),
        Command::Remove { name } => remove(config, &name),
        Command::List => {
            list(config);
            Ok(())
        }
    }
}

/// @agent claude-opus-5-5
fn screens(host: &Host) -> Result<Vec<Screen>> {
    monitors::outputs(host)?
        .into_iter()
        .enumerate()
        .map(|(index, output)| {
            let [width, height] = output.pixels()?;
            let [w, h] = output.logical()?;
            let bounds = [output.pos.x, output.pos.y, w, h];
            Ok(Screen { port: sunshine::port(index), width, height, bounds, output: output.name })
        })
        .collect()
}

/// @agent claude-opus-5-5
fn route_source(host: &Host, destination: &str) -> Result<String> {
    let route = host.command("ip", ["-o", "route", "get", destination]).text()?;
    let mut words = route.split_whitespace();
    words
        .find(|word| *word == "src")
        .and_then(|_| words.next())
        .map(str::to_owned)
        .with_context(|| format!("{host} has no route to {destination}"))
}

/// @agent claude-opus-5-5
fn pin() -> Result<String> {
    let number = u32::from_str_radix(&secret()?[..6], 16)? % 10_000;
    Ok(format!("{number:04}"))
}

/// @agent claude-opus-5-5
fn pair(host: &Host, frame: &Host, address: &str, screen: &Screen) -> Result<()> {
    if sunshine::is_paired(host, screen)? {
        return Ok(());
    }
    let pin = pin()?;
    let target = format!("{address}:{}", screen.port);
    scope(|threads| {
        let moonlight = threads.spawn(|| frame::forward(frame, &["mirror", "pair", &target, &pin]));
        let accepted = sunshine::accept_pin(host, screen, &pin, "Steam Frame");
        let paired = moonlight.join().expect("pairing thread does not panic");
        accepted.and(paired)
    })
}

/// @agent claude-opus-5-5
fn add(
    config: &mut Config,
    target: &str,
    name: Option<String>,
    left_of: Option<String>,
    right_of: Option<String>,
) -> Result<()> {
    let host = Host::new(target);
    intro(format!("Adding {host}"))?;
    let missing: Vec<&str> =
        PACKAGES.into_iter().filter(|(tool, _)| !host.has(tool)).map(|(_, package)| package).collect();
    if !missing.is_empty() {
        log::step(format!("Installing {} on {host}", missing.join(", ")))?;
        host.sudo(&format!("pacman -S --needed --noconfirm {}", missing.join(" ")))?;
    }
    let name = match name {
        Some(name) => name,
        None => host.command("hostname", [] as [&str; 0]).text()?.trim().to_owned(),
    };
    let frame = config.frame();
    let frame_ip = link::frame_address(&host, &frame)?;
    let address = route_source(&host, &frame_ip)?;
    let screens = screens(&host)?;
    for screen in &screens {
        log::step(format!("Streaming {} ({}x{}) on port {}", screen.output, screen.width, screen.height, screen.port))?;
        sunshine::install(&host, &name, screen)?;
        sunshine::wait_ready(&host, screen)?;
    }
    let blocked = |screen: &Screen| {
        !frame
            .shell(&format!("curl -s -o /dev/null --max-time 3 http://{address}:{}/serverinfo", screen.port))
            .succeeds()
    };
    if screens.iter().any(blocked) && host.command("systemctl", ["is-active", "--quiet", "ufw"]).succeeds() {
        let last = screens.last().map_or(sunshine::port(0), |screen| screen.port) + 21;
        log::step(format!("Opening ports 47984-{last} on {host}'s firewall for the Frame"))?;
        if let Err(error) = host.sudo(&format!(
            "ufw allow from {frame_ip} to any port 47984:{last} proto tcp && ufw allow from {frame_ip} to any port 47984:{last} proto udp"
        )) {
            log::warning(format!("The firewall stays closed, {error:#}"))?;
        }
    }
    for screen in &screens {
        let spinner = spinner();
        spinner.start(format!("Pairing {} with the Frame", screen.output));
        pair(&host, &frame, &address, screen)?;
        spinner.stop(format!("{} streams to the Frame", screen.output));
    }
    sound::install(&host, &frame_ip)?;
    log::step(format!("Steam Frame is a sound output on {host}"))?;

    let stale: Vec<String> = config
        .pcs
        .iter()
        .filter(|pc| pc.name == name)
        .flat_map(|pc| pc.screens.iter().filter(|old| !screens.iter().any(|new| new.output == old.output)))
        .map(|screen| screen.output.clone())
        .collect();
    for output in stale {
        sunshine::uninstall(&host, &output)?;
    }
    config.pcs.retain(|pc| pc.name != name);
    let index = match (left_of, right_of) {
        (Some(other), _) => position(config, &other)?,
        (_, Some(other)) => position(config, &other)? + 1,
        _ => config.pcs.len(),
    };
    config.pcs.insert(index, Pc { name: name.clone(), host: target.to_owned(), address, screens });
    config.save()?;
    config.sync_to_frame()?;

    if config.pcs.len() > 1 {
        let spinner = spinner();
        spinner.start("Sharing the mouse between the PCs");
        let addresses = config.pcs.iter().map(|pc| lan_address(&Host::new(&pc.host))).collect::<Result<Vec<_>>>()?;
        lan_mouse::open_firewall(&config.pcs, &addresses)?;
        lan_mouse::install(&config.pcs, &addresses, &lan_mouse::in_a_row(config.pcs.len()))?;
        spinner.stop("The mouse moves across the PCs; their panels in the Frame set the directions");
    }
    outro(format!("{name} is on the Frame, show it with: frame-tools mirror start"))?;
    Ok(())
}

/// @agent claude-opus-5-5
pub fn lan_address(host: &Host) -> Result<String> {
    route_source(host, "1.1.1.1")
}

/// @agent claude-opus-5-5
fn position(config: &Config, name: &str) -> Result<usize> {
    config
        .pcs
        .iter()
        .position(|pc| pc.name == name)
        .with_context(|| format!("no PC named {name}, see: frame-tools pc list"))
}

/// @agent claude-opus-5-5
fn remove(config: &mut Config, name: &str) -> Result<()> {
    let index = position(config, name)?;
    let pc = config.pcs.remove(index);
    let host = Host::new(&pc.host);
    for screen in &pc.screens {
        sunshine::uninstall(&host, &screen.output)?;
    }
    sound::uninstall(&host)?;
    config.save()?;
    config.sync_to_frame()?;
    log::success(format!("Removed {name}"))?;
    Ok(())
}

/// @agent claude-opus-5-5
fn list(config: &Config) {
    if config.pcs.is_empty() {
        println!("No PCs yet. Add this one with: frame-tools pc add");
    }
    for pc in &config.pcs {
        println!("{} ({}, {})", pc.name, pc.host, pc.address);
        for screen in &pc.screens {
            println!("  {}  {}x{}  port {}", screen.output, screen.width, screen.height, screen.port);
        }
    }
}
