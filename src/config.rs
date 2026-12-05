use std::env;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::link;
use crate::pc::sunshine::Screen;
use crate::phone::Phone;
use crate::utils::host::{Host, home};

const FRAME_CONFIG: &str = ".config/frame-tools/config.toml";

/// @agent claude-opus-5-5
#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub frame: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hotspot_password: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<Phone>,
    #[serde(rename = "pc", skip_serializing_if = "Vec::is_empty")]
    pub pcs: Vec<Pc>,
}

/// @agent claude-opus-5-5
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pc {
    pub name: String,
    pub host: String,
    #[serde(default)]
    pub address: String,
    #[serde(default, rename = "screen")]
    pub screens: Vec<Screen>,
}

impl Default for Config {
    fn default() -> Self {
        Self { frame: "steamos@frame".to_owned(), hotspot_password: String::new(), phone: None, pcs: Vec::new() }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        env::var_os("XDG_CONFIG_HOME")
            .map_or_else(|| home().join(".config"), PathBuf::from)
            .join("frame-tools/config.toml")
    }

    pub fn load() -> Result<Self> {
        let path = Self::path();
        match fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).with_context(|| format!("{} is not valid", path.display())),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error).with_context(|| format!("could not read {}", path.display())),
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path();
        let text = toml::to_string_pretty(self)?;
        fs::create_dir_all(path.parent().expect("config path has a parent"))?;
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)
            .and_then(|mut file| file.write_all(text.as_bytes()))
            .with_context(|| format!("could not write {}", path.display()))
    }

    pub fn frame(&self) -> Host {
        let frame = Host::new(&self.frame);
        match link::dongle_address() {
            Some(address) => frame.via(address),
            None => frame,
        }
    }

    pub fn sync_to_frame(&self) -> Result<()> {
        let frame = self.frame();
        let mut remote: Self = match frame.read(FRAME_CONFIG) {
            Ok(text) => toml::from_str(&text).with_context(|| format!("{FRAME_CONFIG} on the Frame is not valid"))?,
            Err(_) => Self::default(),
        };
        remote.frame = "local".to_owned();
        remote.pcs.clone_from(&self.pcs);
        frame.write(FRAME_CONFIG, toml::to_string_pretty(&remote)?.as_bytes())
    }
}
