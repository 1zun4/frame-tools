use std::env;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use tungstenite::{Message, client};

use crate::utils::host::{Run, home};

const SHORTCUT: u64 = 0x4000_0000;

/// @agent claude-opus-5-5
#[derive(Debug, Deserialize)]
pub struct Shortcut {
    pub appid: u32,
    pub name: String,
}

/// @agent claude-opus-5-5
pub fn evaluate(script: &str) -> Result<Value> {
    let targets: Vec<Value> = serde_json::from_str(
        &Command::new("curl")
            .args(["-fsS", "--max-time", "5", "http://127.0.0.1:8080/json"])
            .text()
            .context("Steam's debug port 127.0.0.1:8080 does not answer, is Steam running?")?,
    )?;
    let url = targets
        .iter()
        .find(|target| target["title"] == "SharedJSContext")
        .and_then(|target| target["webSocketDebuggerUrl"].as_str())
        .context("Steam has no SharedJSContext open yet")?;
    let address = url.trim_start_matches("ws://").split('/').next().unwrap_or_default();
    let stream = TcpStream::connect(address)?;
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    let (mut socket, _) = client(url, stream)?;
    let request = json!({
        "id": 1,
        "method": "Runtime.evaluate",
        "params": { "expression": script, "awaitPromise": true, "returnByValue": true },
    });
    socket.send(Message::text(request.to_string()))?;
    loop {
        let Message::Text(text) = socket.read()? else { continue };
        let reply: Value = serde_json::from_str(&text)?;
        if reply["id"] != 1 {
            continue;
        }
        let result = &reply["result"];
        if let Some(exception) = result.get("exceptionDetails") {
            bail!("Steam rejected the script: {}", exception["exception"]["description"]);
        }
        return Ok(result["result"]["value"].clone());
    }
}

/// @agent claude-opus-5-5
pub fn wait(timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        match evaluate("typeof appStore !== 'undefined' && appStore.allApps.length > 0") {
            Ok(Value::Bool(true)) => return Ok(()),
            result if Instant::now() >= deadline => {
                bail!("Steam is not ready after {}s: {:?}", timeout.as_secs(), result.err())
            }
            _ => sleep(Duration::from_secs(5)),
        }
    }
}

/// @agent claude-opus-5-5
pub fn is_game_running() -> bool {
    fs::read_dir("/proc").is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            fs::read(entry.path().join("cmdline")).is_ok_and(|cmdline| {
                let mut args = cmdline.split(|&byte| byte == 0);
                args.next().is_some_and(|program| program.ends_with(b"/reaper"))
                    && args.next() == Some(b"SteamLaunch".as_slice())
            })
        })
    })
}

/// @agent claude-opus-5-5
pub fn devkit_games() -> PathBuf {
    home().join("devkit-game")
}

/// @agent claude-opus-5-5
pub fn register(game_id: &str, argv: &[&str], settings: &Value) -> Result<()> {
    let games = devkit_games();
    fs::create_dir_all(games.join(game_id))?;
    let _ = fs::remove_file(home().join(".config/inhibit-short-session-tracker"));
    fs::write(games.join(format!("{game_id}-argv.json")), serde_json::to_string(argv)?)?;
    fs::write(games.join(format!("{game_id}-settings.json")), settings.to_string())?;

    let pid = fs::read_to_string(home().join(".steam/steam.pid")).context("Steam is not running")?;
    ensure!(Path::new("/proc").join(pid.trim()).exists(), "Steam is not running");
    let token = fs::read_to_string(home().join(".steam/steam.token"))?;

    let replies = env::temp_dir().join(format!("frame-tools-{}", process::id()));
    fs::create_dir_all(&replies)?;
    let reply = replies.join("registered");
    let result = send_devkit(
        &token,
        &format!("create-shortcut?response={}&gameid={game_id}", quote_plus(&reply.to_string_lossy())),
    )
    .and_then(|()| wait_for_reply(&reply));
    let _ = fs::remove_dir_all(&replies);
    result
}

/// @agent claude-opus-5-5
fn send_devkit(token: &str, command: &str) -> Result<()> {
    let mut pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .open(home().join(".steam/steam.pipe"))
        .context("cannot open Steam's command pipe")?;
    pipe.write_all(format!("devkit-1 steam://devkit-1/{token}/{command}\n").as_bytes())?;
    Ok(())
}

/// @agent claude-opus-5-5
fn wait_for_reply(path: &Path) -> Result<()> {
    let error = path.with_extension("error");
    let lock = path.with_extension("lock");
    for _ in 0..10 {
        sleep(Duration::from_secs(1));
        if error.exists() {
            bail!("Steam refused the shortcut: {}", fs::read_to_string(&error)?.trim());
        }
        if path.exists() && !lock.exists() {
            return Ok(());
        }
    }
    bail!("Steam did not answer the shortcut request")
}

/// @agent claude-opus-5-5
fn quote_plus(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => quoted.push(byte as char),
            b' ' => quoted.push('+'),
            _ => {
                let _ = write!(quoted, "%{byte:02X}");
            }
        }
    }
    quoted
}

/// @agent claude-opus-5-5
pub fn take_over_devkit_shortcut(game_id: &str, name: &str, launch_options: &str) -> Result<u32> {
    let script = format!(
        "(async () => {{
            const p = {};
            for (let i = 0; i < 15; i++) {{
                const app = appStore.allApps.find((a) => a.app_type === {SHORTCUT} && a.display_name === 'Devkit Game: ' + p.id);
                if (app) {{
                    SteamClient.Apps.SetShortcutName(app.appid, p.name);
                    SteamClient.Apps.SetShortcutLaunchOptions(app.appid, p.options);
                    return app.appid;
                }}
                await new Promise((r) => setTimeout(r, 1000));
            }}
            return null;
        }})()",
        json!({ "id": game_id, "name": name, "options": launch_options })
    );
    evaluate(&script)?
        .as_u64()
        .and_then(|appid| u32::try_from(appid).ok())
        .with_context(|| format!("Steam did not list the shortcut for {game_id}"))
}

/// @agent claude-opus-5-5
pub fn find_shortcut(game_id: &str) -> Result<Option<Shortcut>> {
    let script = format!(
        "(async () => {{
            const dir = {};
            const details = (appid) => new Promise((resolve) => {{
                const handle = SteamClient.Apps.RegisterForAppDetails(appid, (d) => {{ handle.unregister(); resolve(d); }});
                setTimeout(() => resolve(null), 3000);
            }});
            for (const app of appStore.allApps.filter((a) => a.app_type === {SHORTCUT})) {{
                const d = await details(app.appid);
                if (d && [dir, dir + '/'].includes(d.strShortcutStartDir)) {{
                    return {{ appid: app.appid, name: app.display_name }};
                }}
            }}
            return null;
        }})()",
        json!(devkit_games().join(game_id).to_string_lossy())
    );
    Ok(serde_json::from_value(evaluate(&script)?)?)
}

/// @agent claude-opus-5-5
pub fn set_launch_options(appid: u32, launch_options: &str) -> Result<()> {
    evaluate(&format!(
        "(() => {{
            const app = appStore.allApps.find((a) => a.appid === {appid});
            return app && app.app_type === {SHORTCUT}
                ? SteamClient.Apps.SetShortcutLaunchOptions({appid}, {options})
                : SteamClient.Apps.SetAppLaunchOptions({appid}, {options});
        }})()",
        options = json!(launch_options)
    ))?;
    Ok(())
}

/// @agent claude-opus-5-5
pub fn remove_shortcut(appid: u32) -> Result<()> {
    evaluate(&format!("SteamClient.Apps.RemoveShortcut({appid})"))?;
    Ok(())
}

/// @agent claude-opus-5-5
pub fn remove_shortcut_named(name: &str) -> Result<()> {
    evaluate(&format!(
        "appStore.allApps.filter((a) => a.app_type === {SHORTCUT} && a.display_name === {}).forEach((a) => SteamClient.Apps.RemoveShortcut(a.appid))",
        json!(name)
    ))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::quote_plus;

    #[test]
    fn quotes_like_python() {
        assert_eq!(quote_plus("/tmp/frame tools/registered"), "%2Ftmp%2Fframe+tools%2Fregistered");
    }
}
