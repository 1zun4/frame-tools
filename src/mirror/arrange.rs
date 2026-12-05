use std::io::{BufRead, BufReader, Write, stdout};
use std::process::Stdio;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use cliclack::log;
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::frame::Reported;
use crate::mirror;
use crate::mirror::openvr::{Overlays, Placement};
use crate::pc;
use crate::pc::lan_mouse;
use crate::pc::monitors;
use crate::utils::host::Host;
use crate::wayvr::ipc::Ipc;

/// @agent claude-opus-5-5
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Panel {
    pub pc: String,
    pub output: String,
    pub center: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub width: f32,
    pub pixels: [u32; 2],
}

/// @agent claude-opus-5-5
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// @agent claude-opus-5-5
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Panel {
    pub fn new(pc: &str, output: &str, placement: Placement, pixels: [u32; 2]) -> Self {
        Self {
            pc: pc.to_owned(),
            output: output.to_owned(),
            center: placement.center,
            right: placement.right,
            up: placement.up,
            width: placement.width,
            pixels,
        }
    }

    fn height(&self) -> f32 {
        self.width * self.pixels[1] as f32 / self.pixels[0] as f32
    }

    pub fn moved_from(&self, other: &Self) -> bool {
        let far = |a: [f32; 3], b: [f32; 3], limit: f32| a.iter().zip(b).any(|(a, b)| (a - b).abs() > limit);
        far(self.center, other.center, 0.02) || far(self.right, other.right, 0.02) || far(self.up, other.up, 0.02)
    }
}

impl Side {
    pub fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }
}

impl Rect {
    fn overlaps(&self, other: &Self) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }
}

/// @agent claude-opus-5-5
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// @agent claude-opus-5-5
fn distance(a: &Panel, b: &Panel) -> f32 {
    a.center.iter().zip(b.center).map(|(a, b)| (a - b) * (a - b)).sum::<f32>().sqrt()
}

/// @agent claude-opus-5-5
fn relative(from: &Panel, to: &Panel) -> [f32; 4] {
    let delta = [to.center[0] - from.center[0], to.center[1] - from.center[1], to.center[2] - from.center[2]];
    let (dx, dy) = (dot(delta, from.right), dot(delta, from.up));
    let across = dx.abs() / ((from.width + to.width) / 2.0);
    let along = dy.abs() / ((from.height() + to.height()) / 2.0);
    [dx, dy, across, along]
}

/// @agent claude-opus-5-5
fn stacked(a: &Panel, b: &Panel) -> bool {
    let [_, _, across, along] = relative(a, b);
    across < 0.5 && along < 0.5
}

/// @agent claude-opus-5-5
pub fn side(from: &Panel, to: &Panel) -> (Side, f32) {
    let [dx, dy, across, along] = relative(from, to);
    let scale = from.pixels[0] as f32 / from.width;
    if across >= along {
        (if dx > 0.0 { Side::Right } else { Side::Left }, -dy * scale)
    } else {
        (if dy > 0.0 { Side::Top } else { Side::Bottom }, dx * scale)
    }
}

/// @agent claude-opus-5-5
fn beside(start: i32, length: i32, own: i32, offset: f32) -> i32 {
    let ideal = start + length / 2 + offset.round() as i32 - own / 2;
    ideal.clamp(start - own + 1, start + length - 1)
}

/// @agent claude-opus-5-5
pub fn arrange(panels: &[&Panel], sizes: &[[i32; 2]]) -> Vec<Rect> {
    let mut rects: Vec<Option<Rect>> = vec![None; panels.len()];
    let Some(&[w, h]) = sizes.first() else { return Vec::new() };
    rects[0] = Some(Rect { x: 0, y: 0, w, h });
    loop {
        let next = (0..panels.len())
            .filter(|&unplaced| rects[unplaced].is_none())
            .flat_map(|unplaced| {
                (0..panels.len()).filter(|&placed| rects[placed].is_some()).map(move |placed| (unplaced, placed))
            })
            .min_by(|a, b| distance(panels[a.0], panels[a.1]).total_cmp(&distance(panels[b.0], panels[b.1])));
        let Some((unplaced, placed)) = next else { break };
        let (side, offset) = side(panels[placed], panels[unplaced]);
        let anchor = rects[placed].expect("placed panels have a rect");
        let [w, h] = sizes[unplaced];
        let mut rect = match side {
            Side::Right => Rect { x: anchor.x + anchor.w, y: beside(anchor.y, anchor.h, h, offset), w, h },
            Side::Left => Rect { x: anchor.x - w, y: beside(anchor.y, anchor.h, h, offset), w, h },
            Side::Top => Rect { x: beside(anchor.x, anchor.w, w, offset), y: anchor.y - h, w, h },
            Side::Bottom => Rect { x: beside(anchor.x, anchor.w, w, offset), y: anchor.y + anchor.h, w, h },
        };
        while let Some(other) = rects.iter().flatten().find(|other| rect.overlaps(other)).copied() {
            match side {
                Side::Right => rect.x = other.x + other.w,
                Side::Left => rect.x = other.x - rect.w,
                Side::Top => rect.y = other.y - rect.h,
                Side::Bottom => rect.y = other.y + other.h,
            }
        }
        rects[unplaced] = Some(rect);
    }
    let rects: Vec<Rect> = rects.into_iter().flatten().collect();
    let left = rects.iter().map(|rect| rect.x).min().unwrap_or(0);
    let top = rects.iter().map(|rect| rect.y).min().unwrap_or(0);
    rects.into_iter().map(|rect| Rect { x: rect.x - left, y: rect.y - top, ..rect }).collect()
}

/// @agent claude-opus-5-5
pub fn neighbors(pcs: &[String], panels: &[Panel]) -> Vec<Vec<(Side, usize)>> {
    pcs.iter()
        .enumerate()
        .map(|(index, pc)| {
            let mut nearest: Vec<(Side, usize, f32)> = Vec::new();
            for (other, other_pc) in pcs.iter().enumerate().filter(|&(other, _)| other != index) {
                let closest = panels
                    .iter()
                    .filter(|panel| panel.pc == *pc)
                    .flat_map(|mine| {
                        panels.iter().filter(|panel| panel.pc == *other_pc).map(move |theirs| (mine, theirs))
                    })
                    .min_by(|a, b| distance(a.0, a.1).total_cmp(&distance(b.0, b.1)));
                let Some((mine, theirs)) = closest else { continue };
                let (side, _) = side(mine, theirs);
                let far = distance(mine, theirs);
                match nearest.iter_mut().find(|(known, _, _)| *known == side) {
                    Some(entry) if entry.2 <= far => {}
                    Some(entry) => *entry = (side, other, far),
                    None => nearest.push((side, other, far)),
                }
            }
            nearest.into_iter().map(|(side, other, _)| (side, other)).collect()
        })
        .collect()
}

/// @agent claude-opus-5-5
pub fn in_a_row(count: usize) -> Vec<Vec<(Side, usize)>> {
    (0..count)
        .map(|index| {
            let mut sides = Vec::new();
            if index > 0 {
                sides.push((Side::Left, index - 1));
            }
            if index + 1 < count {
                sides.push((Side::Right, index + 1));
            }
            sides
        })
        .collect()
}

/// @agent claude-opus-5-5
fn panels(config: &Config, overlays: &Overlays, ipc: &mut Ipc) -> Result<Vec<Panel>> {
    let windows = mirror::windows(config, ipc)?;
    Ok(config
        .pcs
        .iter()
        .flat_map(|pc| pc.screens.iter().map(move |screen| (pc, screen)))
        .filter_map(|(pc, screen)| {
            let window = windows.iter().find(|window| window.pc == pc.name && window.output == screen.output)?;
            let placement = overlays.placement(&format!("wlx-{}", window.overlay))?;
            Some(Panel::new(&pc.name, &screen.output, placement, [screen.width, screen.height]))
        })
        .collect())
}

/// @agent claude-opus-5-5
fn changed(before: &[Panel], after: &[Panel]) -> bool {
    before.len() != after.len()
        || before
            .iter()
            .zip(after)
            .any(|(before, after)| before.pc != after.pc || before.output != after.output || after.moved_from(before))
}

/// @agent claude-opus-5-5
pub fn print(config: &Config, watch: bool) -> Result<()> {
    let overlays = Overlays::connect()?;
    let mut ipc = Ipc::connect(Duration::from_secs(15))?;
    let mut last = panels(config, &overlays, &mut ipc)?;
    if !watch {
        println!("{}", serde_json::to_string(&last)?);
        return Ok(());
    }
    let mut sent: Option<Vec<Panel>> = None;
    let mut sent_at = Instant::now();
    loop {
        sleep(Duration::from_millis(500));
        let current = panels(config, &overlays, &mut ipc)?;
        let fresh = sent.as_ref().is_none_or(|sent| changed(sent, &current));
        if !changed(&last, &current) && (fresh || sent_at.elapsed() > Duration::from_secs(10)) {
            writeln!(stdout(), "{}", serde_json::to_string(&current)?)?;
            sent = Some(current.clone());
            sent_at = Instant::now();
        }
        last = current;
    }
}

/// @agent claude-opus-5-5
fn apply(config: &Config, panels: &[Panel], sides: &mut Option<Vec<Vec<(Side, usize)>>>) -> Result<bool> {
    let mut changed = false;
    for pc in &config.pcs {
        let mine: Vec<&Panel> = pc
            .screens
            .iter()
            .filter_map(|screen| panels.iter().find(|panel| panel.pc == pc.name && panel.output == screen.output))
            .collect();
        if mine.is_empty()
            || mine.len() != pc.screens.len()
            || mine.iter().enumerate().any(|(index, a)| mine[index + 1..].iter().any(|b| stacked(a, b)))
        {
            continue;
        }
        let host = Host::new(&pc.host);
        let outputs = monitors::outputs(&host)?;
        let output = |name: &str| {
            outputs
                .iter()
                .find(|output| output.name == name)
                .with_context(|| format!("{} has no screen {name}", pc.name))
        };
        let sizes = mine.iter().map(|panel| output(&panel.output)?.logical()).collect::<Result<Vec<_>>>()?;
        let positions: Vec<(String, i32, i32)> = mine
            .iter()
            .zip(arrange(&mine, &sizes))
            .map(|(panel, rect)| (panel.output.clone(), rect.x, rect.y))
            .collect();
        let moved = positions
            .iter()
            .map(|(name, x, y)| output(name).map(|output| (output.pos.x, output.pos.y) != (*x, *y)))
            .collect::<Result<Vec<_>>>()?;
        if moved.contains(&true) {
            monitors::move_outputs(&host, &positions)?;
            log::success(format!("The monitors of {} follow their panels", pc.name))?;
            changed = true;
        }
    }
    if config.pcs.len() < 2 || !config.pcs.iter().all(|pc| panels.iter().any(|panel| panel.pc == pc.name)) {
        return Ok(changed);
    }
    let names: Vec<String> = config.pcs.iter().map(|pc| pc.name.clone()).collect();
    let next = neighbors(&names, panels);
    if sides.as_ref() != Some(&next) {
        let addresses =
            config.pcs.iter().map(|pc| pc::lan_address(&Host::new(&pc.host))).collect::<Result<Vec<_>>>()?;
        lan_mouse::install(&config.pcs, &addresses, &next)?;
        log::success("The mouse crosses between the PCs the way their panels sit")?;
        *sides = Some(next);
        changed = true;
    }
    Ok(changed)
}

/// @agent claude-opus-5-5
pub fn follow(config: &Config, watch: bool) -> Result<()> {
    let frame = config.frame();
    let args = if watch { ["mirror", "layout", "--watch"].as_slice() } else { ["mirror", "layout"].as_slice() };
    let mut sides = None;
    let mut applied: Option<Vec<Panel>> = None;
    loop {
        let mut child = frame
            .command(".local/bin/frame-tools", args)
            .stdout(Stdio::piped())
            .spawn()
            .context("could not start ssh")?;
        let stdout = child.stdout.take().expect("stdout is piped");
        for line in BufReader::new(stdout).lines() {
            let panels: Vec<Panel> = serde_json::from_str(&line?).context("the Frame sent no panel layout")?;
            if !watch && panels.is_empty() {
                bail!("no PC panel is open in the Frame, open them with: frame-tools mirror start");
            }
            if applied.as_ref().is_some_and(|applied| !changed(applied, &panels)) {
                continue;
            }
            match apply(config, &panels, &mut sides) {
                Ok(moved) => {
                    if !moved && !watch {
                        log::info(
                            "Nothing to move: the monitors already sit like their panels, or the panels overlap",
                        )?;
                    }
                    applied = Some(panels);
                }
                Err(error) if !watch => return Err(error),
                Err(error) => log::warning(format!("{error:#}"))?,
            }
        }
        let status = child.wait()?;
        if !watch {
            return if status.success() { Ok(()) } else { Err(Reported.into()) };
        }
        sleep(Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::{Panel, Rect, Side, arrange, neighbors, side};

    fn panel(pc: &str, output: &str, x: f32, y: f32, width: f32, pixels: [u32; 2]) -> Panel {
        Panel {
            pc: pc.to_owned(),
            output: output.to_owned(),
            center: [x, y, -1.0],
            right: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            width,
            pixels,
        }
    }

    #[test]
    fn side_by_side_stays_side_by_side() {
        let left = panel("pc", "DP-2", -0.6, 0.0, 1.0, [1920, 1080]);
        let right = panel("pc", "DP-1", 0.6, 0.05, 1.2, [2560, 1440]);
        assert_eq!(side(&left, &right).0, Side::Right);
        let rects = arrange(&[&left, &right], &[[1920, 1080], [2560, 1440]]);
        assert_eq!(rects[0].x, 0);
        assert_eq!(rects[1].x, 1920);
        assert!(rects[1].y < 1080 && rects[0].y < rects[1].y + 1440);
    }

    #[test]
    fn monitor_moved_up_goes_on_top() {
        let lower = panel("pc", "DP-1", 0.0, 0.0, 1.2, [2560, 1440]);
        let upper = panel("pc", "DP-2", 0.1, 0.65, 1.0, [1920, 1080]);
        let rects = arrange(&[&lower, &upper], &[[2560, 1440], [1920, 1080]]);
        assert_eq!(rects[1].y, 0);
        assert_eq!(rects[0].y, 1080);
        assert!(rects[1].x > rects[0].x && rects[1].x < rects[0].x + 2560);
    }

    #[test]
    fn three_in_a_row_do_not_overlap() {
        let a = panel("pc", "A", -1.0, 0.0, 1.0, [1920, 1080]);
        let b = panel("pc", "B", 0.0, 0.0, 1.0, [1920, 1080]);
        let c = panel("pc", "C", 1.0, 0.0, 1.0, [1920, 1080]);
        let rects = arrange(&[&b, &a, &c], &[[1920, 1080]; 3]);
        assert_eq!(rects[1], Rect { x: 0, y: 0, w: 1920, h: 1080 });
        assert_eq!(rects[0].x, 1920);
        assert_eq!(rects[2].x, 3840);
    }

    #[test]
    fn pcs_find_each_other() {
        let pcs = ["desk".to_owned(), "laptop".to_owned()];
        let panels = [
            panel("desk", "DP-1", 0.0, 0.0, 1.0, [1920, 1080]),
            panel("laptop", "eDP-1", 0.0, -0.7, 0.6, [1920, 1200]),
        ];
        let sides = neighbors(&pcs, &panels);
        assert_eq!(sides[0], vec![(Side::Bottom, 1)]);
        assert_eq!(sides[1], vec![(Side::Top, 0)]);
    }
}
