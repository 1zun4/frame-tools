use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::utils::host::{Host, Run, home};
use crate::utils::vdf::{self, Value};

const FLATPAK: &str = "com.valvesoftware.Steam";

/// @agent claude-opus-5-5
pub struct Shortcut<'a> {
    pub name: &'a str,
    pub exe: &'a Path,
    pub launch_options: &'a str,
}

/// @agent claude-opus-5-5
fn is_flatpak() -> bool {
    home().join(".var/app").join(FLATPAK).join(".local/share/Steam").is_dir()
}

/// @agent claude-opus-5-5
pub fn root() -> PathBuf {
    if is_flatpak() {
        home().join(".var/app").join(FLATPAK).join(".local/share/Steam")
    } else {
        home().join(".local/share/Steam")
    }
}

/// @agent claude-opus-5-5
pub fn use_steamvr_for_openxr() -> Result<()> {
    let config =
        if is_flatpak() { home().join(".var/app").join(FLATPAK).join("config") } else { home().join(".config") };
    let active = config.join("openxr/1/active_runtime.json");
    if active.exists() {
        return Ok(());
    }
    let runtime = root().join("steamapps/common/SteamVR/steamxr_linux64.json");
    if !runtime.exists() {
        bail!("SteamVR is not installed in this PC's Steam");
    }
    fs::create_dir_all(active.parent().expect("runtime file has a folder"))?;
    symlink(runtime, active)?;
    Ok(())
}

/// @agent claude-opus-5-5
pub fn open_firewall(frame_addresses: &[String]) -> Result<()> {
    if !Command::new("systemctl").args(["is-active", "--quiet", "ufw"]).succeeds() {
        return Ok(());
    }
    let rules: Vec<String> = frame_addresses
        .iter()
        .flat_map(|address| {
            [("27031:27036", "udp"), ("27036:27037", "tcp"), ("10400", "udp")]
                .map(|(ports, proto)| format!("ufw allow from {address} to any port {ports} proto {proto}"))
        })
        .collect();
    Host::Local.sudo(&rules.join(" && "))
}

/// @agent claude-opus-5-5
fn client() -> Command {
    if is_flatpak() {
        let mut command = Command::new("flatpak");
        command.args(["run", FLATPAK]);
        command
    } else {
        Command::new("steam")
    }
}

/// @agent claude-opus-5-5
pub fn is_running() -> bool {
    Command::new("pgrep").args(["-x", "steam"]).succeeds()
}

/// @agent claude-opus-5-5
pub fn shutdown() -> Result<()> {
    client().arg("-shutdown").stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    let deadline = Instant::now() + Duration::from_secs(60);
    while is_running() {
        if Instant::now() > deadline {
            bail!("Steam did not quit");
        }
        sleep(Duration::from_secs(1));
    }
    Ok(())
}

/// @agent claude-opus-5-5
pub fn start() -> Result<()> {
    Command::new("setsid")
        .arg("-f")
        .arg(client().get_program())
        .args(client().get_args())
        .arg("-silent")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .run()
}

/// @agent claude-opus-5-5
fn shortcut_appid(shortcut: &Shortcut) -> u32 {
    let exe = format!("\"{}\"", shortcut.exe.display());
    crc32fast::hash(format!("{exe}{}", shortcut.name).as_bytes()) | 0x8000_0000
}

/// @agent claude-opus-5-5
pub fn add_shortcut(shortcut: &Shortcut) -> Result<u32> {
    let appid = shortcut_appid(shortcut);
    let users = fs::read_dir(root().join("userdata")).context("Steam on this PC has no user yet")?;
    for user in users.flatten().filter(|user| user.file_name() != "0") {
        let path = user.path().join("config/shortcuts.vdf");
        let mut file = match fs::read(&path) {
            Ok(bytes) => vdf::parse(&bytes)?,
            Err(_) => Value::Map(vec![("shortcuts".to_owned(), Value::Map(Vec::new()))]),
        };
        let Some(Value::Map(entries)) = file.get_mut("shortcuts") else {
            bail!("{} has no shortcuts list", path.display());
        };
        entries.retain(|(_, entry)| entry.get("AppName") != Some(&Value::Text(shortcut.name.to_owned())));
        for (index, (key, _)) in entries.iter_mut().enumerate() {
            *key = index.to_string();
        }
        let dir = shortcut.exe.parent().expect("exe has a folder");
        entries.push((
            entries.len().to_string(),
            Value::Map(vec![
                ("appid".to_owned(), Value::Int(appid)),
                ("AppName".to_owned(), Value::Text(shortcut.name.to_owned())),
                ("Exe".to_owned(), Value::Text(format!("\"{}\"", shortcut.exe.display()))),
                ("StartDir".to_owned(), Value::Text(format!("\"{}\"", dir.display()))),
                ("icon".to_owned(), Value::Text(String::new())),
                ("ShortcutPath".to_owned(), Value::Text(String::new())),
                ("LaunchOptions".to_owned(), Value::Text(shortcut.launch_options.to_owned())),
                ("IsHidden".to_owned(), Value::Int(0)),
                ("AllowDesktopConfig".to_owned(), Value::Int(1)),
                ("AllowOverlay".to_owned(), Value::Int(1)),
                ("OpenVR".to_owned(), Value::Int(1)),
                ("Devkit".to_owned(), Value::Int(0)),
                ("DevkitGameID".to_owned(), Value::Text(String::new())),
                ("DevkitOverrideAppID".to_owned(), Value::Int(0)),
                ("LastPlayTime".to_owned(), Value::Int(0)),
                ("FlatpakAppID".to_owned(), Value::Text(String::new())),
                ("tags".to_owned(), Value::Map(Vec::new())),
            ]),
        ));
        fs::create_dir_all(path.parent().expect("config has a folder"))?;
        fs::write(&path, vdf::write(&file))?;
    }
    set_compat_tool(appid, "proton_experimental")?;
    Ok(appid)
}

/// @agent claude-opus-5-5
fn set_compat_tool(appid: u32, tool: &str) -> Result<()> {
    let path = root().join("config/config.vdf");
    let text = fs::read_to_string(&path).with_context(|| format!("could not read {}", path.display()))?;
    let updated = with_compat_tool(&text, appid, tool).context("Steam's config.vdf has no CompatToolMapping")?;
    fs::write(&path, updated)?;
    Ok(())
}

/// @agent claude-opus-5-5
fn with_compat_tool(config: &str, appid: u32, tool: &str) -> Option<String> {
    let key = format!("\"{appid}\"");
    let start = config.find("\"CompatToolMapping\"")?;
    let open = start + config[start..].find('{')?;
    if config[open..].lines().take_while(|line| line.trim() != "}").any(|line| line.trim() == key) {
        return Some(config.to_owned());
    }
    let indent = config[..start].rsplit('\n').next().unwrap_or_default();
    let inner = format!("{indent}\t");
    let entry = format!(
        "\n{inner}{key}\n{inner}{{\n{inner}\t\"name\"\t\t\"{tool}\"\n{inner}\t\"config\"\t\t\"\"\n{inner}\t\"priority\"\t\t\"250\"\n{inner}}}"
    );
    let mut updated = config.to_owned();
    updated.insert_str(open + 1, &entry);
    Some(updated)
}

#[cfg(test)]
mod tests {
    use super::with_compat_tool;

    #[test]
    fn compat_tool_goes_into_the_mapping_once() {
        let config = "\t\t\t\t\"CompatToolMapping\"\n\t\t\t\t{\n\t\t\t\t}\n";
        let once = with_compat_tool(config, 2_147_483_649, "proton_experimental").unwrap();
        assert!(
            once.contains("\t\t\t\t\t\"2147483649\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"name\"\t\t\"proton_experimental\"")
        );
        assert_eq!(with_compat_tool(&once, 2_147_483_649, "proton_experimental").unwrap(), once);
        assert!(with_compat_tool("\"Other\"\n{\n}\n", 1, "proton").is_none());
    }
}
