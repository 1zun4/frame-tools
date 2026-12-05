use anyhow::Result;
use clap::Subcommand;
use cliclack::log;
use serde::{Deserialize, Serialize};
use toml::{Table, Value};

use crate::config::Config;
use crate::frame;
use crate::utils::files::edit_toml;
use crate::utils::flatpak;
use crate::utils::host::home;

pub const RUSTDESK: &str = "com.rustdesk.RustDesk";

/// @agent claude-opus-5-5
#[derive(Subcommand)]
pub enum Command {
    #[command(
        about = "Remember the phone. On it, in RustDesk: start sharing, turn on direct IP access, set a permanent password"
    )]
    Pair {
        #[arg(help = "The phone's address in the home network, e.g. 192.168.1.20")]
        address: String,
        #[arg(long, help = "RustDesk's permanent password on the phone")]
        password: String,
    },
    #[command(about = "Forget the phone")]
    Remove,
}

/// @agent claude-opus-5-5
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Phone {
    pub address: String,
    pub password: String,
}

/// @agent claude-opus-5-5
pub fn run(command: Command, config: &mut Config) -> Result<()> {
    if !frame::is_local() {
        let args = match command {
            Command::Pair { address, password } => {
                vec!["phone".to_owned(), "pair".to_owned(), address, "--password".to_owned(), password]
            }
            Command::Remove => vec!["phone".to_owned(), "remove".to_owned()],
        };
        return frame::forward(&config.frame(), &args);
    }
    match command {
        Command::Pair { address, password } => {
            flatpak::install(RUSTDESK, "RustDesk")?;
            config.phone = Some(Phone { address, password });
            config.save()?;
            log::success("Phone remembered, it opens with: frame-tools mirror start")?;
        }
        Command::Remove => {
            config.phone = None;
            config.save()?;
            log::success("Phone forgotten")?;
        }
    }
    Ok(())
}

/// @agent claude-opus-5-5
fn fit_to_window(phone: &Phone) -> Result<()> {
    let config = home().join(".var/app/com.rustdesk.RustDesk/config/rustdesk");
    let adaptive = || Value::String("adaptive".to_owned());
    let window = || {
        Value::String(
            r#"{"width":720.0,"height":1440.0,"offsetWidth":0.0,"offsetHeight":0.0,"isMaximized":false,"isFullscreen":false}"#
                .to_owned(),
        )
    };
    edit_toml(&config.join("RustDesk_default.toml"), |table| {
        if let Value::Table(options) = table.entry("options").or_insert_with(|| Value::Table(Table::new())) {
            options.insert("view_style".to_owned(), adaptive());
        }
    })?;
    edit_toml(&config.join("RustDesk_local.toml"), |table| {
        if let Value::Table(flutter) = table.entry("ui_flutter").or_insert_with(|| Value::Table(Table::new())) {
            flutter.insert("wm_RemoteDesktop".to_owned(), window());
        }
    })?;
    let peer = config.join("peers").join(format!("{}.toml", phone.address));
    if peer.exists() {
        edit_toml(&peer, |table| {
            table.insert("view_style".to_owned(), adaptive());
            if let Value::Table(flutter) = table.entry("ui_flutter").or_insert_with(|| Value::Table(Table::new())) {
                flutter.insert("wm_RemoteDesktop".to_owned(), window());
            }
        })?;
    }
    Ok(())
}

/// @agent claude-opus-5-5
pub fn command(phone: &Phone) -> Result<Vec<String>> {
    flatpak::install(RUSTDESK, "RustDesk")?;
    fit_to_window(phone)?;
    Ok([RUSTDESK, "--connect", &phone.address, "--password", &phone.password].map(str::to_owned).to_vec())
}
