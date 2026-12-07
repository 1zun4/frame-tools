use std::fs;
use std::path::PathBuf;

use anyhow::Result;
use serde_json::{Value, json};

use crate::config::Config;
use crate::mirror::sources::app_id;
use crate::mirror::{overlay_name, sizes};
use crate::utils::host::home;
use crate::wayvr::decorated;

/// @agent claude-opus-5-5
fn path() -> PathBuf {
    home().join(".config/wayvr/conf.d/zz-saved-state.json5")
}

/// @agent claude-opus-5-5
pub fn read() -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(path()).ok()?).ok()
}

/// @agent claude-opus-5-5
pub fn write(state: &Value) -> Result<()> {
    fs::write(path(), serde_json::to_string_pretty(state)?)?;
    Ok(())
}

/// @agent claude-opus-5-5
pub fn place_phone(state: &mut Value) -> bool {
    let overlay = "wayvr/app/8:rustdesk";
    let size = decorated([720, 1440]);
    let mut changed = false;
    for set in state["sets"].as_array_mut().into_iter().flatten().filter(|set| set["name"] != "global") {
        let overlays = &mut set["overlays"];
        if overlays[overlay]["positioning"].get("FollowHead").is_some() {
            continue;
        }
        overlays[overlay] = json!({
            "alpha": 1.0,
            "grabbable": true,
            "interactable": true,
            "positioning": { "FollowHead": { "lerp": 0.0 } },
            "curvature": null,
            "additive": false,
            "saved_transform": [0.36, 0.0, 0.0, 0.0, 0.3289, -0.1464, 0.0, 0.1464, 0.3289, 0.0, -0.22, -0.5],
            "block_input": true,
            "angle_fade": false,
            "align_to_hmd": false,
        });
        changed = true;
    }
    if changed && let Some(attribs) = state["attribs"].as_array_mut() {
        attribs.retain(|entry| entry[0] != overlay);
        attribs.push(json!([overlay, [{ "WindowSize": size }]]));
    }
    changed
}

/// @agent claude-opus-5-5
pub fn place_screens(state: &mut Value, config: &Config) -> bool {
    let mut changed = false;
    let mut left = 0.0;
    let mut placed = Vec::new();
    for pc in &config.pcs {
        let screens = &pc.screens;
        let min_x = screens.iter().map(|screen| screen.bounds[0]).min().unwrap_or_default();
        let max_x = screens.iter().map(|screen| screen.bounds[0] + screen.bounds[2]).max().unwrap_or_default();
        let min_y = screens.iter().map(|screen| screen.bounds[1]).min().unwrap_or_default();
        let max_y = screens.iter().map(|screen| screen.bounds[1] + screen.bounds[3]).max().unwrap_or_default();
        let middle_y = f64::from(min_y + max_y) / 2.0;
        for screen in screens {
            let [x, y, width, height] = screen.bounds.map(f64::from);
            let center = [left + (x - f64::from(min_x) + width / 2.0) * 0.0006, (middle_y - y - height / 2.0) * 0.0006];
            placed.push((app_id(pc, screen), width * 0.0006, center));
        }
        left += f64::from(max_x - min_x) * 0.0006 + 0.1;
    }
    let shift = (left - 0.1) / 2.0;
    for ((name, width, [x, y]), size) in placed.into_iter().zip(sizes(config)) {
        let overlay = overlay_name(&name);
        let entry = json!({
            "alpha": 1.0,
            "grabbable": true,
            "interactable": true,
            "positioning": "Anchored",
            "curvature": null,
            "additive": false,
            "saved_transform": [width, 0.0, 0.0, 0.0, width, 0.0, 0.0, 0.0, width, x - shift, y, -1.0],
            "block_input": false,
            "angle_fade": false,
            "align_to_hmd": false,
        });
        for set in state["sets"].as_array_mut().into_iter().flatten().filter(|set| set["name"] != "global") {
            if set["overlays"][&overlay] != entry {
                set["overlays"][&overlay] = entry.clone();
                changed = true;
            }
        }
        if let Some(attribs) = state["attribs"].as_array_mut() {
            let wanted = json!([overlay, [{ "WindowSize": decorated(size) }]]);
            if !attribs.contains(&wanted) {
                attribs.retain(|entry| entry[0] != overlay);
                attribs.push(wanted);
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{place_phone, place_screens};
    use crate::config::{Config, Pc};
    use crate::pc::sunshine::Screen;

    #[test]
    fn places_the_phone_once_per_set() {
        let mut state = json!({
            "sets": [
                { "name": "", "overlays": { "wayvr/app/8:rustdesk": { "positioning": "Floating" } } },
                { "name": "global", "overlays": {} },
            ],
            "attribs": [["wayvr/app/8:rustdesk", [{ "WindowSize": [2570, 1498] }]]],
        });
        assert!(place_phone(&mut state));
        assert_eq!(state["sets"][0]["overlays"]["wayvr/app/8:rustdesk"]["positioning"]["FollowHead"]["lerp"], 0.0);
        assert_eq!(state["sets"][1]["overlays"], json!({}));
        assert_eq!(state["attribs"][0][1][0]["WindowSize"], json!([730, 1498]));
        assert!(!place_phone(&mut state));
    }

    #[test]
    fn screens_keep_the_monitor_layout() {
        let screen =
            |output: &str, bounds| Screen { output: output.to_owned(), port: 0, width: 1920, height: 1080, bounds };
        let config = Config {
            pcs: vec![Pc {
                name: "pc".to_owned(),
                host: "local".to_owned(),
                address: String::new(),
                screens: vec![screen("DP-1", [0, 0, 2560, 1440]), screen("DP-2", [2560, 360, 1920, 1080])],
            }],
            ..Config::default()
        };
        let mut state = json!({ "sets": [{ "name": "", "overlays": {} }], "attribs": [] });
        assert!(place_screens(&mut state, &config));
        let overlays = &state["sets"][0]["overlays"];
        let left = &overlays["wayvr/app/19:frame-tools.pc.DP-1"];
        let right = &overlays["wayvr/app/19:frame-tools.pc.DP-2"];
        let at = |entry: &serde_json::Value, index: usize| entry["saved_transform"][index].as_f64().unwrap();
        assert_eq!(left["positioning"], "Anchored");
        assert!((at(left, 9) + at(right, 9) - (1280.0 - 2240.0 + 3520.0 - 2240.0) * 0.0006).abs() < 1e-9);
        assert!((at(right, 9) - at(left, 9) - 2240.0 * 0.0006).abs() < 1e-9);
        assert!((at(left, 10) - at(right, 10) - 180.0 * 0.0006).abs() < 1e-9);
        assert!((at(left, 0) - 2560.0 * 0.0006).abs() < 1e-9);
        assert!(!place_screens(&mut state, &config));
    }
}
