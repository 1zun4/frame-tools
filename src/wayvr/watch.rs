use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::frame;
use crate::utils::host::home;
use crate::utils::web::fetch;
use crate::wayvr::VERSION;

/// @agent claude-opus-5-5
pub fn path() -> PathBuf {
    home().join(".config/wayvr/theme/gui/watch.xml")
}

/// @agent claude-opus-5-5
pub fn layout() -> Result<String> {
    let cache = home().join(format!(".cache/frame-tools/wayvr-{VERSION}-watch.xml"));
    let upstream = match fs::read_to_string(&cache) {
        Ok(upstream) => upstream,
        Err(_) => {
            let upstream = fetch(&format!(
                "https://raw.githubusercontent.com/wayvr-org/wayvr/{VERSION}/wayvr/src/assets/gui/watch.xml"
            ))?;
            fs::create_dir_all(cache.parent().expect("cache has a folder"))?;
            fs::write(&cache, &upstream)?;
            upstream
        }
    };
    let block = include_str!("../../assets/wayvr/watch.xml").replace("FRAME_TOOLS", &frame::binary().to_string_lossy());
    with_block(&upstream, &block)
}

/// @agent claude-opus-5-5
fn with_block(layout: &str, block: &str) -> Result<String> {
    let anchor = layout
        .find("<!-- All other elements inside the container -->")
        .context("WayVR's watch layout changed, frame-tools cannot add to it")?;
    let line = layout[..anchor].rfind('\n').map_or(0, |newline| newline + 1);
    Ok(format!("{}{block}{}", &layout[..line], &layout[line..]))
}

#[cfg(test)]
mod tests {
    use super::with_block;

    #[test]
    fn puts_the_block_above_the_other_elements() {
        let layout = "<div>\n      <!-- All other elements inside the container -->\n</div>\n";
        let added = with_block(layout, "      <div id=\"frame_tools\" />\n").expect("anchor found");
        assert!(added.find("frame_tools") < added.find("All other elements"));
        assert!(with_block("<div/>", "").is_err());
    }
}
