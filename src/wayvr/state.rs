use std::fs;
use std::path::PathBuf;

use anyhow::Result;
use serde_json::{Value, json};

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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::place_phone;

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
}
