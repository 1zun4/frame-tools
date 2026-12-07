use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::json;

use crate::utils::host::{Host, Run, home};
use crate::utils::vdf::{self, Value};

const FLATPAK: &str = "com.valvesoftware.Steam";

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
    let steamvr = root().join("steamapps/common/SteamVR");
    if !steamvr.join("bin/linux64/vrclient.so").exists() {
        bail!("SteamVR is not installed in this PC's Steam");
    }
    let runtime = json!({
        "file_format_version": "1.0.0",
        "runtime": {
            "name": "SteamVR",
            "VALVE_runtime_is_steamvr": true,
            "library_path": steamvr.join("bin/linux64/vrclient.so"),
        }
    });
    let _ = fs::remove_file(&active);
    fs::create_dir_all(active.parent().expect("runtime file has a folder"))?;
    fs::write(active, serde_json::to_string_pretty(&runtime)?)?;
    Ok(())
}

/// @agent claude-opus-5-5
pub fn start_steamvr() -> Result<()> {
    let is_up = |name: &str| Command::new("pgrep").args(["-x", name]).succeeds();
    if !is_up("vrserver") {
        Command::new("steam").arg("steam://run/250820").stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    }
    let deadline = Instant::now() + Duration::from_secs(90);
    while !is_up("vrcompositor") {
        if Instant::now() > deadline {
            bail!("the Frame did not connect to SteamVR on this PC");
        }
        sleep(Duration::from_secs(1));
    }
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
pub fn remove_shortcut(name: &str) -> Result<()> {
    let Ok(users) = fs::read_dir(root().join("userdata")) else {
        return Ok(());
    };
    for user in users.flatten() {
        let path = user.path().join("config/shortcuts.vdf");
        let Ok(bytes) = fs::read(&path) else { continue };
        let mut file = vdf::parse(&bytes)?;
        let Some(Value::Map(entries)) = file.get_mut("shortcuts") else { continue };
        let before = entries.len();
        entries.retain(|(_, entry)| entry.get("AppName") != Some(&Value::Text(name.to_owned())));
        if entries.len() == before {
            continue;
        }
        for (index, (key, _)) in entries.iter_mut().enumerate() {
            *key = index.to_string();
        }
        fs::write(&path, vdf::write(&file))?;
    }
    Ok(())
}

/// @agent claude-opus-5-5
pub fn set_launch_options(appid: u32, launch_options: &str) -> Result<()> {
    let users = fs::read_dir(root().join("userdata")).context("Steam on this PC has no user yet")?;
    for user in users.flatten().filter(|user| user.file_name() != "0") {
        let path = user.path().join("config/localconfig.vdf");
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let updated = with_launch_options(&text, appid, launch_options)
            .with_context(|| format!("{} has no apps list", path.display()))?;
        fs::write(&path, updated)?;
    }
    Ok(())
}

/// @agent claude-opus-5-5
fn with_launch_options(config: &str, appid: u32, launch_options: &str) -> Option<String> {
    let escaped = launch_options.replace('\\', "\\\\").replace('"', "\\\"");
    let steam = config.find("\"Valve\"").and_then(|valve| config[valve..].find("\"Steam\"").map(|at| valve + at))?;
    let apps = steam + config[steam..].find("\n\t\t\t\t\"apps\"")? + 1;
    let open = apps + config[apps..].find('{')?;
    let close = open + block_end(&config[open..])?;
    let key = format!("\"{appid}\"");
    let mut lines: Vec<String> = config[open + 1..close].lines().map(str::to_owned).collect();
    let line = format!("\t\t\t\t\t\t\"LaunchOptions\"\t\t\"{escaped}\"");
    match lines.iter().position(|line| line.trim() == key) {
        Some(at) => {
            let end = at + lines[at..].iter().position(|line| line.trim() == "}" && line.starts_with("\t\t\t\t\t}"))?;
            match lines[at..end].iter().position(|line| line.trim_start().starts_with("\"LaunchOptions\"")) {
                Some(existing) => lines[at + existing] = line,
                None => lines.insert(end, line),
            }
        }
        None => lines
            .splice(1..1, [format!("\t\t\t\t\t{key}"), "\t\t\t\t\t{".to_owned(), line, "\t\t\t\t\t}".to_owned()])
            .for_each(drop),
    }
    Some(format!("{}{}\n{}", &config[..=open], lines.join("\n"), &config[close..]))
}

/// @agent claude-opus-5-5
fn block_end(text: &str) -> Option<usize> {
    let mut depth = 0;
    let mut quoted = false;
    let mut escaped = false;
    for (index, char) in text.char_indices() {
        match char {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '{' if !quoted => depth += 1,
            '}' if !quoted => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::with_launch_options;

    const CONFIG: &str = "\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t\t\"620980\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"Playtime\"\t\t\"62\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n";

    #[test]
    fn launch_options_land_in_the_app_and_replace_old_ones() {
        let once = with_launch_options(CONFIG, 620_980, "run \"x\" %command%").unwrap();
        assert!(once.contains(
            "\"Playtime\"\t\t\"62\"\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"run \\\"x\\\" %command%\"\n\t\t\t\t\t}"
        ));
        let twice = with_launch_options(&once, 620_980, "other %command%").unwrap();
        assert_eq!(twice.matches("LaunchOptions").count(), 1);
        assert!(twice.contains("\"other %command%\""));
        let new = with_launch_options(CONFIG, 1, "a").unwrap();
        assert!(new.contains("\t\t\t\t{\n\t\t\t\t\t\"1\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"a\"\n\t\t\t\t\t}\n\t\t\t\t\t\"620980\""));
    }
}
