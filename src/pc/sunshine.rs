use std::fmt::Write as _;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::utils::host::{Host, Run, secret};

const BASE_PORT: u16 = 47989;
const UNIT: &str = include_str!("../../assets/systemd/frame-tools-sunshine@.service");

/// @agent claude-opus-5-5
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub output: String,
    pub port: u16,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub bounds: [i32; 4],
}

/// @agent claude-opus-5-5
pub fn port(index: usize) -> u16 {
    BASE_PORT + 100 * u16::try_from(index).expect("fewer than 600 screens")
}

/// @agent claude-opus-5-5
fn dir(output: &str) -> String {
    format!(".config/frame-tools/sunshine/{output}")
}

/// @agent claude-opus-5-5
fn config(home: &str, pc: &str, screen: &Screen) -> String {
    let dir = format!("{home}/{}", dir(&screen.output));
    let mut text = String::new();
    for (key, value) in [
        ("sunshine_name", format!("{pc} {}", screen.output)),
        ("port", screen.port.to_string()),
        ("capture", "kwin".to_owned()),
        ("output_name", screen.output.clone()),
        ("origin_web_ui_allowed", "pc".to_owned()),
        ("upnp", "disabled".to_owned()),
        ("stream_audio", "disabled".to_owned()),
        ("file_state", format!("{dir}/state.json")),
        ("credentials_file", format!("{dir}/credentials.json")),
        ("file_apps", format!("{dir}/apps.json")),
        ("log_path", format!("{dir}/sunshine.log")),
        ("pkey", format!("{dir}/key.pem")),
        ("cert", format!("{dir}/cert.pem")),
    ] {
        let _ = writeln!(text, "{key} = {value}");
    }
    text
}

/// @agent claude-opus-5-5
pub fn install(host: &Host, pc: &str, screen: &Screen) -> Result<()> {
    let dir = dir(&screen.output);
    let home = host.shell("printf %s \"$HOME\"").text()?;
    host.install_unit("frame-tools-sunshine@.service", UNIT)?;
    host.write(&format!("{dir}/sunshine.conf"), config(&home, pc, screen).as_bytes())?;
    host.write(
        &format!("{dir}/apps.json"),
        json!({ "env": {}, "apps": [{ "name": "Desktop", "image-path": "desktop.png" }] }).to_string().as_bytes(),
    )?;
    let password = match host.read(&format!("{dir}/password")) {
        Ok(password) if !password.trim().is_empty() => password.trim().to_owned(),
        _ => {
            let password = secret()?;
            host.shell(&format!("umask 077 && printf %s {password} > {dir}/password")).run()?;
            password
        }
    };
    host.shell(&format!("sunshine {dir}/sunshine.conf --creds frame-tools {password} >/dev/null 2>&1"))
        .run()
        .context("could not set Sunshine's login")?;
    let unit = format!("frame-tools-sunshine@{}.service", screen.output);
    host.systemctl(&["enable", &unit]).run()?;
    host.systemctl(&["restart", &unit]).run()?;
    Ok(())
}

/// @agent claude-opus-5-5
pub fn uninstall(host: &Host, output: &str) -> Result<()> {
    let unit = format!("frame-tools-sunshine@{output}.service");
    host.systemctl(&["disable", "--now", &unit]).run()?;
    host.command("rm", ["-rf", &dir(output)]).run()
}

/// @agent claude-opus-5-5
fn api(host: &Host, screen: &Screen, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
    let dir = dir(&screen.output);
    let url = format!("https://localhost:{}/api/{path}", screen.port + 1);
    let mut script = format!("curl -fsSk --max-time 5 -X {method} -u frame-tools:\"$(cat {dir}/password)\" {url}");
    if let Some(body) = body {
        let _ = write!(script, " -H 'Content-Type: application/json' -d {}", shell_words::quote(&body.to_string()));
    }
    let text = host.shell(&script).text()?;
    Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// @agent claude-opus-5-5
pub fn wait_ready(host: &Host, screen: &Screen) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    while api(host, screen, "GET", "clients/list", None).is_err() {
        if Instant::now() > deadline {
            bail!(
                "Sunshine for {} does not answer, see ~/{}/sunshine.log on {host}",
                screen.output,
                dir(&screen.output)
            );
        }
        sleep(Duration::from_secs(1));
    }
    Ok(())
}

/// @agent claude-opus-5-5
pub fn accept_pin(host: &Host, screen: &Screen, pin: &str, client: &str) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let pending = api(host, screen, "GET", "pin", None)?;
        if let Some(pairing) = pending["pairings"].as_array().and_then(|pairings| pairings.first()) {
            let reply = api(
                host,
                screen,
                "POST",
                "pin",
                Some(&json!({ "pairing_id": pairing["id"], "pin": pin, "name": client })),
            )?;
            if reply["status"] == false {
                bail!("Sunshine for {} refused the PIN", screen.output);
            }
            return Ok(());
        }
        if Instant::now() > deadline {
            bail!("Moonlight did not ask Sunshine for {} to pair", screen.output);
        }
        sleep(Duration::from_millis(500));
    }
}

/// @agent claude-opus-5-5
pub fn is_paired(host: &Host, screen: &Screen) -> Result<bool> {
    let clients = api(host, screen, "GET", "clients/list", None)?;
    Ok(clients["named_certs"].as_array().is_some_and(|certs| !certs.is_empty()))
}
