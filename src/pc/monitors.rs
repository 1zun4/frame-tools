use anyhow::{Context, Result};
use serde::Deserialize;

use crate::utils::host::{Host, Run};

const SESSION: &str = "export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}; \
    export WAYLAND_DISPLAY=${WAYLAND_DISPLAY:-$(cd \"$XDG_RUNTIME_DIR\" && ls -d wayland-? | head -n 1)}; ";

/// @agent claude-opus-5-5
#[derive(Deserialize)]
struct Layout {
    outputs: Vec<Output>,
}

/// @agent claude-opus-5-5
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Output {
    pub name: String,
    enabled: bool,
    connected: bool,
    pub pos: Point,
    #[serde(default = "one")]
    pub scale: f64,
    current_mode_id: String,
    modes: Vec<Mode>,
}

/// @agent claude-opus-5-5
#[derive(Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// @agent claude-opus-5-5
#[derive(Deserialize)]
struct Mode {
    id: String,
    size: Size,
}

/// @agent claude-opus-5-5
#[derive(Deserialize)]
struct Size {
    width: u32,
    height: u32,
}

/// @agent claude-opus-5-5
fn one() -> f64 {
    1.0
}

impl Output {
    pub fn pixels(&self) -> Result<[u32; 2]> {
        self.modes
            .iter()
            .find(|mode| mode.id == self.current_mode_id)
            .map(|mode| [mode.size.width, mode.size.height])
            .with_context(|| format!("{} has no current mode", self.name))
    }

    pub fn logical(&self) -> Result<[i32; 2]> {
        let [width, height] = self.pixels()?;
        let scale = |value: u32| (f64::from(value) / self.scale).round() as i32;
        Ok([scale(width), scale(height)])
    }
}

/// @agent claude-opus-5-5
pub fn outputs(host: &Host) -> Result<Vec<Output>> {
    let layout: Layout = serde_json::from_str(&host.shell(&format!("{SESSION}kscreen-doctor -j")).text()?)
        .with_context(|| format!("kscreen-doctor on {host} printed no screen layout"))?;
    let mut outputs: Vec<Output> =
        layout.outputs.into_iter().filter(|output| output.enabled && output.connected).collect();
    outputs.sort_by_key(|output| (output.pos.x, output.pos.y));
    Ok(outputs)
}

/// @agent claude-opus-5-5
pub fn move_outputs(host: &Host, positions: &[(String, i32, i32)]) -> Result<()> {
    let args: Vec<String> =
        positions.iter().map(|(output, x, y)| format!("output.{output}.position.{x},{y}")).collect();
    host.shell(&format!("{SESSION}kscreen-doctor {}", shell_words::join(&args))).text()?;
    Ok(())
}
