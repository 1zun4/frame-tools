use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use toml::Table;

/// @agent claude-opus-5-5
pub fn edit_toml(path: &Path, change: impl FnOnce(&mut Table)) -> Result<()> {
    let mut table: Table = match fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).with_context(|| format!("{} is not valid TOML", path.display()))?,
        Err(error) if error.kind() == ErrorKind::NotFound => Table::new(),
        Err(error) => return Err(error.into()),
    };
    change(&mut table);
    fs::create_dir_all(path.parent().expect("file has a folder"))?;
    fs::write(path, toml::to_string(&table)?)?;
    Ok(())
}

/// @agent claude-opus-5-5
pub fn changed_within(path: &Path, window: Duration) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    let recent = meta
        .modified()
        .ok()
        .and_then(|time| SystemTime::now().duration_since(time).ok())
        .is_some_and(|age| age < window);
    recent
        || (meta.is_dir()
            && fs::read_dir(path).into_iter().flatten().flatten().any(|entry| changed_within(&entry.path(), window)))
}

/// @agent claude-opus-5-5
pub fn unique(path: &Path) -> PathBuf {
    let mut candidate = path.to_path_buf();
    let mut n = 1;
    while candidate.exists() {
        candidate =
            path.with_file_name(format!("{}.{n}", path.file_name().expect("path has a name").to_string_lossy()));
        n += 1;
    }
    candidate
}
