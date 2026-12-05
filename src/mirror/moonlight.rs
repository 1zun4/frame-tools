use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

use crate::utils::flatpak;
use crate::utils::host::{Run, home};

pub const MOONLIGHT: &str = "com.moonlight_stream.Moonlight";

/// @agent claude-opus-5-5
pub fn install() -> Result<()> {
    flatpak::install(MOONLIGHT, "Moonlight")
}

/// @agent claude-opus-5-5
fn config_path() -> PathBuf {
    home().join(".var/app/com.moonlight_stream.Moonlight/config/Moonlight Game Streaming Project/Moonlight.conf")
}

/// @agent claude-opus-5-5
fn hosts(conf: &str) -> BTreeMap<usize, Vec<(&str, &str)>> {
    let mut hosts: BTreeMap<usize, Vec<(&str, &str)>> = BTreeMap::new();
    let mut section = "";
    for line in conf.lines() {
        if line.starts_with('[') {
            section = line;
        } else if section == "[hosts]"
            && let Some((index, entry)) = line.split_once('\\')
            && let Ok(index) = index.parse()
            && let Some((key, value)) = entry.split_once('=')
        {
            hosts.entry(index).or_default().push((key, value));
        }
    }
    hosts
}

/// @agent claude-opus-5-5
fn value<'a>(host: &[(&str, &'a str)], name: &str) -> Option<&'a str> {
    host.iter().find(|(key, _)| *key == name).map(|(_, value)| *value)
}

/// @agent claude-opus-5-5
fn is_host(host: &[(&str, &str)], address: &str, port: &str) -> bool {
    value(host, "manualaddress") == Some(address) && value(host, "manualport") == Some(port)
}

/// @agent claude-opus-5-5
fn prepare_config(conf: &str, address: &str, port: &str) -> String {
    let mut out = String::with_capacity(conf.len() + 16);
    let mut section = "";
    let mut mdns = false;
    for line in conf.lines() {
        if line.starts_with('[') {
            section = line;
            out.push_str(line);
            out.push('\n');
            if section == "[General]" {
                out.push_str("mdns=false\n");
                mdns = true;
            }
            continue;
        }
        match section {
            "[General]" if line.starts_with("mdns=") => {}
            "[hosts]" => {}
            _ => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    if !mdns {
        out.insert_str(0, "[General]\nmdns=false\n\n");
    }
    let kept: Vec<_> = hosts(conf).into_values().filter(|host| !is_host(host, address, port)).collect();
    if !kept.is_empty() {
        let start = out.find("[hosts]\n").expect("kept hosts come from a hosts section") + "[hosts]\n".len();
        let mut section = String::new();
        for (index, host) in kept.iter().enumerate() {
            for (key, value) in host {
                let _ = writeln!(section, "{}\\{key}={value}", index + 1);
            }
        }
        let _ = writeln!(section, "size={}", kept.len());
        out.insert_str(start, &section);
    }
    out
}

/// @agent claude-opus-5-5
fn is_paired(conf: &str, address: &str, port: &str) -> bool {
    hosts(conf).values().any(|host| {
        is_host(host, address, port) && value(host, "srvcert").is_some_and(|cert| cert.contains("BEGIN CERTIFICATE"))
    })
}

/// @agent claude-opus-5-5
pub fn pair(host: &str, pin: &str) -> Result<()> {
    install()?;
    let (address, port) = host.rsplit_once(':').unwrap_or((host, "47989"));
    let conf = config_path();
    let current = fs::read_to_string(&conf).unwrap_or_default();
    fs::create_dir_all(conf.parent().expect("Moonlight config has a folder"))?;
    fs::write(&conf, prepare_config(&current, address, port))?;
    let mut moonlight = Command::new("flatpak")
        .args(["run", "--env=QT_QPA_PLATFORM=offscreen", MOONLIGHT, "pair", host, "--pin", pin])
        .env("LANG", "C.UTF-8")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(90);
    let paired = loop {
        if is_paired(&fs::read_to_string(&conf).unwrap_or_default(), address, port) {
            break true;
        }
        if Instant::now() > deadline || moonlight.try_wait()?.is_some() {
            break false;
        }
        sleep(Duration::from_millis(500));
    };
    let _ = Command::new("pkill").args(["-KILL", "-f", &format!("moonlight pair {host} ")]).succeeds();
    let _ = moonlight.wait();
    if !paired {
        bail!("Moonlight did not pair with {host}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{is_paired, prepare_config};

    const CONF: &str = "[General]\nmdns=true\nuniqueid=ab\n\n[hosts]\n1\\manualaddress=10.0.0.2\n1\\manualport=47989\n\
        1\\uuid=A\n2\\manualaddress=10.0.0.2\n2\\manualport=48089\n2\\uuid=B\nsize=2\n";

    #[test]
    fn forgets_only_the_repaired_host() {
        let conf = prepare_config(CONF, "10.0.0.2", "47989");
        assert!(conf.contains("1\\uuid=B\n"));
        assert!(conf.contains("size=1\n"));
        assert!(!conf.contains("uuid=A"));
        assert!(conf.contains("uniqueid=ab\n"));
    }

    #[test]
    fn turns_off_mdns_once() {
        let conf = prepare_config(CONF, "10.0.0.9", "1");
        assert_eq!(conf.matches("mdns=").count(), 1);
        assert!(conf.contains("mdns=false"));
        assert_eq!(prepare_config("", "a", "1"), "[General]\nmdns=false\n\n");
    }

    #[test]
    fn sees_the_pinned_certificate() {
        let paired = format!("{CONF}[x]\n").replace("2\\uuid=B", "2\\srvcert=@ByteArray(-----BEGIN CERTIFICATE-----)");
        assert!(is_paired(&paired, "10.0.0.2", "48089"));
        assert!(!is_paired(&paired, "10.0.0.2", "47989"));
    }
}
