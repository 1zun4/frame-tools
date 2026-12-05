use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use serde_json::{Map, Value};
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
pub fn edit_json(path: &Path, change: impl FnOnce(&mut Value)) -> Result<()> {
    let mut value = match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).with_context(|| format!("{} is not valid JSON", path.display()))?,
        Err(error) if error.kind() == ErrorKind::NotFound => Value::Object(Map::new()),
        Err(error) => return Err(error.into()),
    };
    change(&mut value);
    fs::create_dir_all(path.parent().expect("file has a folder"))?;
    fs::write(path, serde_json::to_string_pretty(&value)?)?;
    Ok(())
}

/// @agent claude-opus-5-5
pub fn newest(files: &[PathBuf]) -> Option<&PathBuf> {
    files
        .iter()
        .filter(|path| path.exists())
        .max_by_key(|path| fs::metadata(path).and_then(|meta| meta.modified()).ok())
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::newest;

    #[test]
    fn ignores_missing_files() {
        let missing = PathBuf::from("/nonexistent/PlayerData.dat");
        let present = PathBuf::from("/etc/os-release");
        assert_eq!(newest(&[missing, present.clone()]), Some(&present));
    }
}
