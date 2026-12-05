use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

use anyhow::{Context, Result, bail};

use crate::utils::host::home;

const SOURCE_LINE: &str = r#"source "${SCRIPT_DIR}/liblepton/liblepton.sh""#;
const OVERRIDES: &str = include_str!("../../assets/lepton-overrides.sh");

/// @agent claude-opus-5-5
pub fn apps() -> PathBuf {
    home().join(".local/share/Steam/lepton-apps")
}

/// @agent claude-opus-5-5
pub fn stock() -> PathBuf {
    home().join(".local/share/Steam/steamapps/common/Lepton/lepton")
}

/// @agent claude-opus-5-5
pub fn extractor() -> PathBuf {
    home().join(".local/share/Steam/steamapps/common/Lepton/liblepton/apk_extractor/bin/apk-info-extractor")
}

/// @agent claude-opus-5-5
fn patch(stock: &str, dir: &Path) -> Option<String> {
    let mut lines = stock.lines();
    if !lines.clone().any(|line| line == SOURCE_LINE) || !lines.any(|line| line.starts_with("SCRIPT_DIR=")) {
        return None;
    }
    let mut patched = String::with_capacity(stock.len() + OVERRIDES.len() + 64);
    for line in stock.lines() {
        if line.starts_with("SCRIPT_DIR=") {
            patched.push_str(&format!("SCRIPT_DIR=\"{}\"\n", dir.display()));
            continue;
        }
        patched.push_str(line);
        patched.push('\n');
        if line == SOURCE_LINE {
            patched.push_str(OVERRIDES);
        }
    }
    Some(patched)
}

/// @agent claude-opus-5-5
pub fn launch(command: Vec<OsString>) -> Result<()> {
    let Some((program, args)) = command.split_first() else {
        bail!("no command to launch, set the launch options to: frame-tools android launch %command%");
    };
    let stock = stock();
    let script = apps().join("lepton.sh");
    let text = fs::read_to_string(&stock).with_context(|| format!("Lepton is not installed at {}", stock.display()))?;
    let replacement = match patch(&text, stock.parent().expect("Lepton script has a parent")) {
        Some(patched) => {
            let part = script.with_extension(format!("{}.part", process::id()));
            fs::write(&part, patched)?;
            fs::set_permissions(&part, fs::Permissions::from_mode(0o755))?;
            fs::rename(&part, &script)?;
            script.into_os_string()
        }
        None => {
            eprintln!("frame-tools: Lepton's launcher changed, running it without keeping app data");
            stock.clone().into_os_string()
        }
    };
    let swap = |arg: &OsString| {
        if Path::new(arg) == stock { replacement.clone() } else { arg.clone() }
    };
    let error = Command::new(swap(program)).args(args.iter().map(swap)).exec();
    Err(error).context("could not start Lepton")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{OVERRIDES, SOURCE_LINE, patch};

    #[test]
    fn inlines_overrides_after_liblepton() {
        let stock = format!("#!/bin/bash\nSCRIPT_DIR=\"$(dirname \"$0\")\"\n{SOURCE_LINE}\nmain \"$@\"\n");
        let patched = patch(&stock, Path::new("/lepton")).expect("stock script matches");
        assert!(patched.contains("SCRIPT_DIR=\"/lepton\"\n"));
        let after_source = patched.split_once(&format!("{SOURCE_LINE}\n")).expect("source line kept").1;
        assert!(after_source.starts_with(OVERRIDES));
        assert!(after_source.ends_with("main \"$@\"\n"));
    }

    #[test]
    fn refuses_unknown_launchers() {
        assert_eq!(patch("#!/bin/bash\nexec lepton-ng \"$@\"\n", Path::new("/lepton")), None);
    }
}
