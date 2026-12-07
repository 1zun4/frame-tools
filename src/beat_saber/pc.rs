use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{IsTerminal, stdin};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, bail};
use cliclack::{confirm, intro, log, outro};

use crate::beat_saber::LOCAL_LOW;
use crate::beat_saber::lock::Lock;
use crate::config::Config;
use crate::frame;
use crate::link;
use crate::pc::steam;
use crate::utils::host::{Host, Run};

const UNIT: &str = "frame-tools-beat-saber.service";
const SHARED_FILES: [&str; 3] = ["PlayerData.dat", "LocalLeaderboards.dat", "LocalDailyLeaderboards.dat"];

/// @agent claude-opus-5-5
fn base() -> PathBuf {
    steam::root().parent().expect("Steam has a parent folder").join("frame-tools/beat-saber")
}

/// @agent claude-opus-5-5
pub fn install(config: &Config) -> Result<()> {
    intro("Playing the Frame's Beat Saber on this PC")?;
    if !Host::Local.has("sshfs") {
        log::step("Installing sshfs")?;
        Host::Local.sudo("pacman -S --needed --noconfirm sshfs")?;
    }
    let base = base();
    let mount = base.join("frame");
    let unit = include_str!("../../assets/systemd/frame-tools-beat-saber.service")
        .replace("FRAME", &config.frame)
        .replace("MOUNT", &mount.to_string_lossy());
    let _ = Host::Local.systemctl(&["stop", UNIT]).succeeds();
    Host::Local.install_unit(UNIT, &unit)?;
    Host::Local.systemctl(&["enable", UNIT]).run()?;
    Host::Local.systemctl(&["restart", UNIT]).run()?;
    let deadline = Instant::now() + Duration::from_secs(30);
    let instance = loop {
        match instance(&mount) {
            Some(instance) => break instance,
            None if Instant::now() > deadline => {
                bail!("the Frame's Beat Saber did not show up in {}, see: journalctl --user -u {UNIT}", mount.display())
            }
            None => sleep(Duration::from_secs(1)),
        }
    };
    log::success(format!("The Frame's Beat Saber is reachable at {}", mount.display()))?;

    fs::copy(frame::release_asset("yoga-x64.dll")?, base.join("yoga-x64.dll"))?;
    steam::use_steamvr_for_openxr()?;
    let frame_addresses: Vec<String> =
        [link::dongle_address(), link::ssh_address(&Host::new(&config.frame)).ok()].into_iter().flatten().collect();
    if let Err(error) = steam::open_firewall(&frame_addresses) {
        log::warning(format!("The firewall stays closed for Steam's VR stream, {error:#}"))?;
    }
    let wrapper = base.join("frame-tools");
    let part = wrapper.with_extension("part");
    fs::copy(env::current_exe()?, &part)?;
    fs::set_permissions(&part, fs::Permissions::from_mode(0o755))?;
    fs::rename(&part, &wrapper)?;
    let view = steam::root().join("steamapps/common/Beat Saber");
    if fs::symlink_metadata(view.join("Beat Saber.exe")).is_ok_and(|meta| !meta.is_symlink()) {
        bail!("Beat Saber is installed in this PC's Steam already, uninstall it there first");
    }
    build_view(&view, &instance, &base)?;
    let manifest = config.frame().read(".local/share/Steam/steamapps/appmanifest_620980.acf")?;

    let was_running = steam::is_running();
    if was_running {
        if !stdin().is_terminal()
            || !confirm("Steam restarts to add Beat Saber to its library. Restart it now?").interact()?
        {
            bail!("quit Steam, then run this again");
        }
        steam::shutdown()?;
    }
    fs::write(steam::root().join("steamapps/appmanifest_620980.acf"), manifest)?;
    steam::remove_shortcut("Beat Saber")?;
    steam::set_launch_options(
        620_980,
        &format!(
            "{} beat-saber launch {} %command%",
            shell_words::quote(&wrapper.to_string_lossy()),
            shell_words::quote(&view.to_string_lossy())
        ),
    )?;
    if was_running {
        steam::start()?;
    }
    outro("Beat Saber in the Frame's library can now be streamed from this PC")?;
    Ok(())
}

/// @agent claude-opus-5-5
fn instance(mount: &Path) -> Option<PathBuf> {
    fs::read_dir(mount.join("BSInstances"))
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.join(".bs-arm64/backup/Beat Saber.exe").exists())
        .max()
}

/// @agent claude-opus-5-5
fn build_view(view: &Path, instance: &Path, base: &Path) -> Result<()> {
    if view.exists() {
        fs::remove_dir_all(view)?;
    }
    let backup = instance.join(".bs-arm64/backup");
    let mut overrides = HashMap::new();
    collect_files(&backup, Path::new(""), &mut overrides)?;
    overrides.retain(|path, _| !path.starts_with("Libs"));
    overrides.insert(PathBuf::from("Libs/Native/yoga.dll"), base.join("yoga-x64.dll"));
    fs::create_dir_all(base.join("Logs"))?;
    overrides.insert(PathBuf::from("Logs"), base.join("Logs"));
    let mut skipped: Vec<PathBuf> = fs::read_to_string(instance.join(".bs-arm64/added"))
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(PathBuf::from)
        .collect();
    skipped.extend([".bs-arm64", ".frame-tools-lock"].map(PathBuf::from));
    link(view, instance, Path::new(""), &overrides, &skipped)?;
    Ok(())
}

/// @agent claude-opus-5-5
fn collect_files(root: &Path, relative: &Path, files: &mut HashMap<PathBuf, PathBuf>) -> Result<()> {
    for entry in fs::read_dir(root.join(relative))? {
        let entry = entry?;
        let path = relative.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            collect_files(root, &path, files)?;
        } else {
            files.insert(path, entry.path());
        }
    }
    Ok(())
}

/// @agent claude-opus-5-5
fn link(
    view: &Path,
    instance: &Path,
    relative: &Path,
    overrides: &HashMap<PathBuf, PathBuf>,
    skipped: &[PathBuf],
) -> Result<()> {
    fs::create_dir_all(view.join(relative))?;
    for entry in fs::read_dir(instance.join(relative))? {
        let path = relative.join(entry?.file_name());
        if skipped.contains(&path) {
            continue;
        }
        if let Some(target) = overrides.get(&path) {
            symlink(target, view.join(&path))?;
        } else if overrides.keys().chain(skipped).any(|inner| inner.starts_with(&path)) {
            link(view, instance, &path, overrides, skipped)?;
        } else {
            symlink(instance.join(&path), view.join(&path))?;
        }
    }
    Ok(())
}

/// @agent claude-opus-5-5
pub fn launch(view: &Path, command: &[OsString]) -> Result<()> {
    let base = base();
    let instance = instance(&base.join("frame")).with_context(|| {
        format!("the Frame's Beat Saber is not reachable, is the Frame awake? See: journalctl --user -u {UNIT}")
    })?;
    build_view(view, &instance, &base)?;
    steam::use_steamvr_for_openxr()?;
    let lock = Lock::take(&instance)?;
    steam::start_steamvr()?;
    let here =
        PathBuf::from(env::var_os("STEAM_COMPAT_DATA_PATH").context("Steam did not start Beat Saber with Proton")?)
            .join(LOCAL_LOW);
    let frame = base.join("frame/SharedContent/compatdata").join(LOCAL_LOW);
    copy_shared(&frame, &here, SystemTime::UNIX_EPOCH)?;
    let started = SystemTime::now();
    let (program, args) = command.split_first().context("Steam passed no command")?;
    let status = lock.hold(Command::new(program).args(args))?;
    copy_shared(&here, &frame, started)?;
    drop(lock);
    process::exit(status.code().unwrap_or(1))
}

/// @agent claude-opus-5-5
fn copy_shared(from: &Path, to: &Path, changed_after: SystemTime) -> Result<()> {
    fs::create_dir_all(to)?;
    for name in SHARED_FILES {
        let source = from.join(name);
        if fs::metadata(&source).and_then(|meta| meta.modified()).is_ok_and(|modified| modified > changed_after) {
            fs::copy(&source, to.join(name)).with_context(|| format!("could not copy {name}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::link;

    #[test]
    fn view_takes_x64_files_and_leaves_arm64_ones_out() {
        let root = std::env::temp_dir().join(format!("frame-tools-view-{}", std::process::id()));
        let instance = root.join("instance");
        let view = root.join("view");
        for file in
            ["Beat Saber.exe", "dxgi.dll", "Plugins/BSML.dll", "Data/Plugins/ARM64/a.dll", "Data/Plugins/x86_64/b.dll"]
        {
            let path = instance.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, file).unwrap();
        }
        let overrides = HashMap::from([(PathBuf::from("Beat Saber.exe"), root.join("x64.exe"))]);
        let skipped = ["dxgi.dll", "Data/Plugins/ARM64/a.dll"].map(PathBuf::from);
        link(&view, &instance, Path::new(""), &overrides, &skipped).unwrap();

        assert_eq!(fs::read_link(view.join("Beat Saber.exe")).unwrap(), root.join("x64.exe"));
        assert!(!view.join("dxgi.dll").exists());
        assert_eq!(fs::read_link(view.join("Plugins")).unwrap(), instance.join("Plugins"));
        assert!(!view.join("Data/Plugins/ARM64/a.dll").exists());
        assert_eq!(fs::read_link(view.join("Data/Plugins/x86_64")).unwrap(), instance.join("Data/Plugins/x86_64"));
        fs::remove_dir_all(root).unwrap();
    }
}
