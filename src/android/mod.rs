use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process;
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use clap::Subcommand;
use cliclack::{confirm, log};
use serde::{Deserialize, Serialize};
use serde_json::json;
use zip::ZipArchive;

use crate::android::lepton::{apps, extractor};
use crate::config::Config;
use crate::frame::{self, steam};
use crate::utils::files::{changed_within, unique};
use crate::utils::host::{Run, home};

pub mod lepton;

const VR_MARKERS: [&str; 8] = [
    "org.khronos.openxr.intent.category.IMMERSIVE_HMD",
    "com.oculus.intent.category.VR",
    "com.google.intent.category.CARDBOARD",
    "com.google.intent.category.DAYDREAM",
    "android.hardware.vr.headtracking",
    "android.software.vr.mode",
    "oculus.software.handtracking",
    "com.oculus.feature.PASSTHROUGH",
];

/// @agent claude-opus-5-5
#[derive(Subcommand)]
pub enum Command {
    #[command(about = "Add APKs, or update apps already added; data and logins stay")]
    Add {
        #[arg(required = true, help = "APK files; the file name becomes the Steam name")]
        apks: Vec<PathBuf>,
        #[arg(long, help = "Steam name, when adding a single APK")]
        name: Option<String>,
    },
    #[command(about = "List the apps")]
    List,
    #[command(about = "Remove an app with its data and its Steam shortcut")]
    Remove {
        #[arg(help = "Steam name, package or game id")]
        app: String,
        #[arg(long, short, help = "Do not ask")]
        yes: bool,
    },
    #[command(hide = true)]
    Inbox,
    #[command(hide = true)]
    Launch {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<OsString>,
    },
}

/// @agent claude-opus-5-5
#[derive(Debug, Serialize, Deserialize)]
pub struct App {
    #[serde(skip)]
    pub id: String,
    pub name: String,
    pub package: String,
    pub appid: u32,
}

/// @agent claude-opus-5-5
pub fn run(command: Command, config: &Config) -> Result<()> {
    if !frame::is_local() {
        return forward(command, config);
    }
    match command {
        Command::Add { apks, name } => {
            ensure!(name.is_none() || apks.len() == 1, "--name works with a single APK");
            for apk in &apks {
                add(apk, name.as_deref())?;
            }
            Ok(())
        }
        Command::List => list(),
        Command::Remove { app, yes } => remove(&app, yes),
        Command::Inbox => inbox(),
        Command::Launch { command } => lepton::launch(command),
    }
}

/// @agent claude-opus-5-5
fn forward(command: Command, config: &Config) -> Result<()> {
    let target = config.frame();
    match command {
        Command::Add { apks, name } => {
            for apk in &apks {
                let file = apk.file_name().with_context(|| format!("{} is not a file", apk.display()))?;
                let remote = format!(".local/share/Steam/lepton-apps/.incoming/{}", file.to_string_lossy());
                log::step(format!("Copying {} to the Frame", apk.display()))?;
                target.upload(apk, &remote)?;
                let mut args = vec!["android".to_owned(), "add".to_owned(), remote];
                if let Some(name) = &name {
                    args.extend(["--name".to_owned(), name.clone()]);
                }
                frame::forward(&target, &args)?;
            }
            Ok(())
        }
        Command::List => frame::forward(&target, &["android", "list"]),
        Command::Remove { app, yes } => {
            let mut args = vec!["android".to_owned(), "remove".to_owned(), app];
            if yes {
                args.push("--yes".to_owned());
            }
            frame::forward(&target, &args)
        }
        Command::Inbox | Command::Launch { .. } => bail!("this command only runs on the Frame"),
    }
}

/// @agent claude-opus-5-5
pub fn launch_options() -> String {
    format!("{} android launch %command%", shell_words::quote(&frame::binary().to_string_lossy()))
}

/// @agent claude-opus-5-5
pub fn installed() -> Result<Vec<App>> {
    let mut found = Vec::new();
    let entries = match fs::read_dir(apps()) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(found),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let path = entry?.path();
        let Ok(text) = fs::read_to_string(path.join("app.json")) else {
            continue;
        };
        let mut app: App = serde_json::from_str(&text).with_context(|| format!("{} is broken", path.display()))?;
        app.id = path.file_name().expect("entry has a name").to_string_lossy().into_owned();
        found.push(app);
    }
    found.sort_by_key(|app| app.name.to_lowercase());
    Ok(found)
}

impl App {
    pub fn dir(&self) -> PathBuf {
        apps().join(&self.id)
    }

    pub fn save(&self) -> Result<()> {
        fs::write(self.dir().join("app.json"), serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}

/// @agent claude-opus-5-5
fn extract(apk: &Path, flag: &str) -> Result<String> {
    Ok(process::Command::new(extractor()).arg(flag).arg(apk).text()?.trim().to_owned())
}

/// @agent claude-opus-5-5
fn inspect(apk: &Path) -> Result<(bool, bool)> {
    let mut archive = ZipArchive::new(File::open(apk)?).with_context(|| format!("{} is not an APK", apk.display()))?;
    let names: Vec<String> = archive.file_names().filter_map(Result::ok).map(|name| name.into_owned()).collect();
    let mut libs = names.iter().filter(|name| name.starts_with("lib/")).peekable();
    let arm64 = libs.peek().is_none() || libs.any(|name| name.starts_with("lib/arm64-v8a/"));
    let openxr = names.iter().any(|name| name.ends_with("/libopenxr_loader.so"));
    let mut manifest = Vec::new();
    archive.by_name("AndroidManifest.xml")?.read_to_end(&mut manifest)?;
    let vr = openxr || VR_MARKERS.iter().any(|marker| contains(&manifest, marker));
    Ok((arm64, vr))
}

/// @agent claude-opus-5-5
fn contains(manifest: &[u8], marker: &str) -> bool {
    let utf16: Vec<u8> = marker.encode_utf16().flat_map(u16::to_le_bytes).collect();
    [marker.as_bytes(), &utf16[..]].iter().any(|needle| manifest.windows(needle.len()).any(|window| window == *needle))
}

/// @agent claude-opus-5-5
fn game_id(package: &str) -> String {
    package.replace('.', "_").chars().take(64).collect()
}

/// @agent claude-opus-5-5
pub fn apk_in(dir: &Path) -> Option<PathBuf> {
    let base = dir.join("base.apk");
    if base.is_file() {
        return Some(base);
    }
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|extension| extension == "apk") && path.is_file())
}

/// @agent claude-opus-5-5
fn place(apk: &Path, id: &str) -> Result<()> {
    let dir = apps().join(id);
    let game = steam::devkit_games().join(id);
    fs::create_dir_all(&dir)?;
    fs::create_dir_all(&game)?;
    while let Some(old) = apk_in(&dir) {
        fs::remove_file(old)?;
    }
    let base = dir.join("base.apk");
    fs::rename(apk, &base).or_else(|_| fs::copy(apk, &base).and_then(|_| fs::remove_file(apk)))?;
    let link = game.join(format!("{id}.apk"));
    let _ = fs::remove_file(&link);
    symlink(&base, &link)?;
    Ok(())
}

/// @agent claude-opus-5-5
fn lock() -> Result<File> {
    fs::create_dir_all(apps())?;
    let file = File::create(apps().join(".lock"))?;
    file.lock()?;
    Ok(file)
}

/// @agent claude-opus-5-5
fn add(apk: &Path, name: Option<&str>) -> Result<()> {
    let _lock = lock()?;
    let file = apk.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let package = extract(apk, "--print-app-id").unwrap_or_default();
    ensure!(!package.is_empty(), "{file} is not a readable APK");
    ensure!(
        !extract(apk, "--print-activity-name").unwrap_or_default().is_empty(),
        "{package} has no launchable activity"
    );
    let (arm64, vr) = inspect(apk)?;
    ensure!(arm64, "{package} has no arm64-v8a libraries, Lepton cannot run it");

    if let Some(app) = installed()?.into_iter().find(|app| app.package == package) {
        place(apk, &app.id)?;
        log::success(format!("Updated {} ({package}); its data stays", app.name))?;
        return Ok(());
    }

    let id = game_id(&package);
    let name = name.map_or_else(|| file.trim_end_matches(".apk").to_owned(), str::to_owned);
    log::step(format!("Adding {name} ({package})"))?;
    steam::wait(Duration::from_secs(300))?;
    place(apk, &id)?;
    let flatscreen = steam::devkit_games().join(&id).join("lepton-show-flatscreen");
    if vr {
        let _ = fs::remove_file(&flatscreen);
    } else {
        File::create(&flatscreen)?;
    }

    let registered =
        steam::register(&id, &[&format!("{id}.apk")], &json!({ "steam_play": "0", "compat_tool": "lepton" }))
            .and_then(|()| steam::take_over_devkit_shortcut(&id, &name, &launch_options()));
    match registered {
        Ok(appid) => {
            App { id, name: name.clone(), package, appid }.save()?;
            log::success(format!("{name} is in the Steam library"))?;
            Ok(())
        }
        Err(error) => {
            let _ = fs::rename(apps().join(&id).join("base.apk"), apk);
            let _ = fs::remove_dir_all(apps().join(&id));
            let _ = fs::remove_dir_all(steam::devkit_games().join(&id));
            Err(error)
        }
    }
}

/// @agent claude-opus-5-5
fn list() -> Result<()> {
    let apps = installed()?;
    if apps.is_empty() {
        log::info("No apps yet. Add one with: frame-tools android add <file.apk>")?;
        return Ok(());
    }
    let width = apps.iter().map(|app| app.name.len()).max().unwrap_or(0);
    for app in apps {
        let size = apk_in(&app.dir()).and_then(|apk| fs::metadata(apk).ok()).map_or(0, |meta| meta.len());
        println!("{:width$}  {:<40}  {:>6} MB", app.name, app.package, size / 1_000_000);
    }
    Ok(())
}

/// @agent claude-opus-5-5
fn remove(query: &str, yes: bool) -> Result<()> {
    let app = installed()?
        .into_iter()
        .find(|app| app.id == query || app.package == query || app.name.eq_ignore_ascii_case(query))
        .with_context(|| format!("no app named {query}, see: frame-tools android list"))?;
    if !yes && !confirm(format!("Remove {} with all its data and logins?", app.name)).interact()? {
        return Ok(());
    }
    steam::remove_shortcut(app.appid)?;
    let _ = process::Command::new("podman").args(["rm", "-f", &format!("lepton-steamlaunch-{}", app.appid)]).succeeds();
    let steam_root = home().join(".local/share/Steam/steamapps");
    let games = steam::devkit_games();
    for path in [
        app.dir(),
        games.join(&app.id),
        games.join(format!("{}-argv.json", app.id)),
        games.join(format!("{}-env.json", app.id)),
        games.join(format!("{}-settings.json", app.id)),
        steam_root.join("compatdata").join(app.appid.to_string()),
        steam_root.join("shadercache").join(app.appid.to_string()),
    ] {
        let removed = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        if let Err(error) = removed
            && error.kind() != ErrorKind::NotFound
        {
            return Err(error).with_context(|| format!("could not remove {}", path.display()));
        }
    }
    log::success(format!("Removed {}", app.name))?;
    Ok(())
}

/// @agent claude-opus-5-5
fn inbox() -> Result<()> {
    let inbox = apps().join("inbox");
    let failed = apps().join("failed");
    fs::create_dir_all(&inbox)?;
    fs::create_dir_all(&failed)?;
    loop {
        let entries: Vec<PathBuf> =
            fs::read_dir(&inbox)?.map(|entry| entry.map(|entry| entry.path())).collect::<Result<_, _>>()?;
        if entries.is_empty() {
            return Ok(());
        }
        if entries.iter().any(|entry| changed_within(entry, Duration::from_secs(15))) {
            sleep(Duration::from_secs(5));
            continue;
        }
        for entry in entries {
            let name = entry.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            if entry.is_file() && name.ends_with(".apk") && !name.starts_with('.') {
                if let Err(error) = add(&entry, None) {
                    log::error(format!("{name}: {error:#}"))?;
                    if entry.exists() {
                        fs::rename(&entry, unique(&failed.join(&name)))?;
                    }
                }
            } else if !changed_within(&entry, Duration::from_secs(600)) {
                log::warning(format!("{name} is not an APK, moved to {}", failed.display()))?;
                fs::rename(&entry, unique(&failed.join(&name)))?;
            }
        }
        sleep(Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::{contains, game_id};

    #[test]
    fn finds_markers_in_binary_xml() {
        let utf16: Vec<u8> = "android.software.vr.mode".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let manifest = [b"\x03\x00\x08\x00".as_slice(), &utf16, b"\x00\x00"].concat();
        assert!(contains(&manifest, "android.software.vr.mode"));
        assert!(!contains(&manifest, "com.oculus.intent.category.VR"));
    }

    #[test]
    fn game_ids_fit_steam() {
        assert_eq!(game_id("com.miHoYo.GenshinImpact"), "com_miHoYo_GenshinImpact");
        assert_eq!(game_id(&"a.".repeat(50)).len(), 64);
    }
}
