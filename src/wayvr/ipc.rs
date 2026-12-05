use std::io::{Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};

/// @agent claude-opus-5-5
pub struct Ipc {
    stream: UnixStream,
    serial: u64,
}

/// @agent claude-opus-5-5
#[derive(Deserialize)]
struct RawProcess {
    handle: u64,
    userdata: serde_json::Map<String, Value>,
}

/// @agent claude-opus-5-5
pub struct Process {
    pub handle: u64,
    pub label: Option<String>,
}

impl Ipc {
    pub fn connect(wait: Duration) -> Result<Self> {
        let address = SocketAddr::from_abstract_name("/tmp/wayvr_ipc.sock")?;
        let deadline = Instant::now() + wait;
        let stream = loop {
            match UnixStream::connect_addr(&address) {
                Ok(stream) => break stream,
                Err(_) if Instant::now() < deadline => sleep(Duration::from_millis(500)),
                Err(error) => return Err(error).context("WayVR is not running"),
            }
        };
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut ipc = Self { stream, serial: 0 };
        ipc.send(
            &json!({ "Handshake": { "protocol_version": 6, "magic": "wayvr_ipc", "client_name": "frame-tools" } }),
        )?;
        ipc.reply("HandshakeSuccess")?;
        Ok(ipc)
    }

    fn send(&mut self, packet: &Value) -> Result<()> {
        let data = serde_json::to_vec(packet)?;
        let length = u32::try_from(data.len())?.to_be_bytes();
        self.stream.write_all(&[&length[..], &data].concat())?;
        Ok(())
    }

    fn reply(&mut self, name: &str) -> Result<Value> {
        loop {
            let mut length = [0; 4];
            self.stream.read_exact(&mut length)?;
            let mut data = vec![0; u32::from_be_bytes(length) as usize];
            self.stream.read_exact(&mut data)?;
            let mut packet: Value = serde_json::from_slice(&data)?;
            if let Some(reply) = packet.get_mut(name) {
                return Ok(reply.take());
            }
            if let Some(reason) = packet.get("Disconnect") {
                bail!("WayVR closed the connection: {reason}");
            }
        }
    }

    fn request(&mut self, name: &str, params: Value) -> Result<Value> {
        self.serial += 1;
        let packet = if params.is_null() { json!(self.serial) } else { json!([self.serial, params]) };
        self.send(&Value::Object([(name.to_owned(), packet)].into_iter().collect()))?;
        let mut reply = self.reply(&format!("{name}Response"))?;
        Ok(reply[1].take())
    }

    pub fn overlays(&mut self, hidden: bool) -> Result<Vec<String>> {
        let list = self.request("WlxOverlayList", json!({ "visible": true, "hidden": hidden }))?;
        Ok(serde_json::from_value(list["list"].clone())?)
    }

    pub fn windows(&mut self) -> Result<Vec<(String, [u32; 2])>> {
        let mut windows = Vec::new();
        for name in self.overlays(true)?.into_iter().filter(|name| name.starts_with("wayvr/")) {
            let size = self.request("WlxWindowAttribGet", json!({ "overlay": name, "attrib": "WindowSize" }))?;
            if let Ok(size) = serde_json::from_value(size["Ok"]["WindowSize"].clone()) {
                windows.push((name, size));
            }
        }
        Ok(windows)
    }

    pub fn resize(&mut self, window: &str, size: [u32; 2]) -> Result<()> {
        let params = json!({ "overlay": window, "attrib": "WindowSize", "value": { "WindowSize": size } });
        match self.request("WlxWindowAttribSet", params)?.get("Err") {
            Some(error) => bail!("WayVR could not resize {window}: {error}"),
            None => Ok(()),
        }
    }

    pub fn launch(&mut self, label: Option<&str>, argv: &[String], size: [u32; 2]) -> Result<()> {
        let name = label.or_else(|| argv.first().and_then(|program| program.rsplit('/').next())).unwrap_or_default();
        let params = json!({
            "name": name,
            "argv": argv,
            "env": ["LANG=C.UTF-8"],
            "icon": null,
            "resolution": size,
            "pos_mode": "Float",
            "userdata": label.map_or_else(|| json!({}), |label| json!({ "frame-tools": label })),
        });
        match self.request("WvrProcessLaunch", params)?.get("Err") {
            Some(error) => bail!("WayVR could not open {name}: {error}"),
            None => Ok(()),
        }
    }

    pub fn processes(&mut self) -> Result<Vec<Process>> {
        let list = self.request("WvrProcessList", Value::Null)?;
        let processes: Vec<RawProcess> = serde_json::from_value(list["list"].clone())?;
        Ok(processes
            .into_iter()
            .map(|process| Process {
                handle: process.handle,
                label: process.userdata.get("frame-tools").and_then(Value::as_str).map(str::to_owned),
            })
            .collect())
    }

    pub fn terminate(&mut self, handle: u64) -> Result<()> {
        self.send(&json!({ "WvrProcessTerminate": handle }))
    }

    pub fn set_visible(&mut self, overlay: &str, visible: bool) -> Result<()> {
        self.send(&json!({ "WlxOverlaySetVisible": [overlay, visible] }))
    }

    pub fn summon(&mut self) -> Result<()> {
        self.send(&json!({ "WlxSwitchSet": null }))?;
        self.send(&json!("WlxShowHide"))
    }

    pub fn modify_panel(&mut self, overlay: &str, element: &str, command: Value) -> Result<()> {
        self.send(&json!({ "WlxPanelModify": { "overlay": overlay, "element": element, "command": command } }))
    }
}
