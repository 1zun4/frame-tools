use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};

/// @agent claude-opus-5-5
pub struct Lock {
    path: PathBuf,
}

impl Lock {
    pub fn take(instance: &Path) -> Result<Self> {
        let path = instance.join(".frame-tools-lock");
        let holder = fs::read_to_string("/proc/sys/kernel/hostname")?.trim().to_owned();
        let is_fresh = fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age < Duration::from_secs(30)));
        if is_fresh {
            let other = fs::read_to_string(&path).unwrap_or_default();
            if other.trim() != holder {
                bail!("Beat Saber is running on {}, quit it there first", other.trim());
            }
        }
        fs::write(&path, &holder).with_context(|| format!("could not write {}", path.display()))?;
        Ok(Self { path })
    }

    pub fn hold(&self, command: &mut Command) -> Result<ExitStatus> {
        let mut child = command.spawn().context("could not start Beat Saber")?;
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            sleep(Duration::from_secs(5));
            let _ = File::options().write(true).open(&self.path).and_then(|file| file.set_modified(SystemTime::now()));
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
