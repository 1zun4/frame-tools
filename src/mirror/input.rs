use std::collections::HashSet;
use std::fs;
use std::io::{BufReader, Read, Write, stdout};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::{Sender, channel};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, Device, EventType, InputEvent, KeyCode, RelativeAxisCode};

use crate::config::Config;

/// @agent claude-opus-5-5
pub fn grab() -> Result<()> {
    let (sender, receiver) = channel();
    let mut held = HashSet::new();
    let mut scanned = Instant::now() - Duration::from_secs(2);
    let mut out = stdout().lock();
    loop {
        if scanned.elapsed() >= Duration::from_secs(2) {
            scanned = Instant::now();
            for (path, device) in evdev::enumerate() {
                if is_plugged_in(&path, &device) && held.insert(path.clone()) {
                    let sender = sender.clone();
                    spawn(move || read(device, path, &sender));
                }
            }
        }
        match receiver.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(batch)) => out.write_all(&batch)?,
            Ok(Err(path)) => {
                held.remove(&path);
            }
            Err(_) => out.write_all(&encode(InputEvent::new(EventType::SYNCHRONIZATION.0, 0, 0)))?,
        }
        out.flush()?;
    }
}

/// @agent claude-opus-5-5
fn is_plugged_in(path: &Path, device: &Device) -> bool {
    let physical = path
        .file_name()
        .and_then(|name| fs::canonicalize(Path::new("/sys/class/input").join(name)).ok())
        .is_some_and(|sys| !sys.starts_with("/sys/devices/virtual"));
    let keyboard = device.supported_keys().is_some_and(|keys| keys.contains(KeyCode::KEY_A));
    let mouse = device.supported_relative_axes().is_some_and(|axes| axes.contains(RelativeAxisCode::REL_X));
    physical && (keyboard || mouse)
}

/// @agent claude-opus-5-5
fn read(mut device: Device, path: PathBuf, sender: &Sender<Result<Vec<u8>, PathBuf>>) {
    if device.grab().is_ok() {
        while let Ok(events) = device.fetch_events() {
            let batch = events
                .filter(|event| {
                    matches!(event.event_type(), EventType::KEY | EventType::RELATIVE | EventType::SYNCHRONIZATION)
                })
                .flat_map(encode)
                .collect();
            if sender.send(Ok(batch)).is_err() {
                return;
            }
        }
    }
    let _ = sender.send(Err(path));
}

/// @agent claude-opus-5-5
fn encode(event: InputEvent) -> [u8; 8] {
    let mut bytes = [0; 8];
    bytes[..2].copy_from_slice(&event.event_type().0.to_le_bytes());
    bytes[2..4].copy_from_slice(&event.code().to_le_bytes());
    bytes[4..].copy_from_slice(&event.value().to_le_bytes());
    bytes
}

/// @agent claude-opus-5-5
fn decode(bytes: [u8; 8]) -> InputEvent {
    InputEvent::new(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        u16::from_le_bytes([bytes[2], bytes[3]]),
        i32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
    )
}

/// @agent claude-opus-5-5
pub fn forward(config: &Config) -> Result<()> {
    let keys: AttributeSet<KeyCode> = (1..=KeyCode::BTN_TASK.0).map(KeyCode::new).collect();
    let axes: AttributeSet<RelativeAxisCode> = [
        RelativeAxisCode::REL_X,
        RelativeAxisCode::REL_Y,
        RelativeAxisCode::REL_WHEEL,
        RelativeAxisCode::REL_HWHEEL,
        RelativeAxisCode::REL_WHEEL_HI_RES,
        RelativeAxisCode::REL_HWHEEL_HI_RES,
    ]
    .into_iter()
    .collect();
    let mut device = VirtualDevice::builder()
        .and_then(|builder| builder.name("Steam Frame keyboard and mouse").with_keys(&keys))
        .and_then(|builder| builder.with_relative_axes(&axes))
        .and_then(|builder| builder.build())
        .context("could not create the input device, /dev/uinput needs Sunshine's udev rule")?;
    let frame = config.frame();
    let mut pressed = HashSet::new();
    loop {
        let mut child = frame
            .command(".local/bin/frame-tools", ["mirror", "grab"])
            .stdout(Stdio::piped())
            .spawn()
            .context("could not start ssh")?;
        let mut stdout = BufReader::new(child.stdout.take().expect("stdout is piped"));
        let mut batch = Vec::new();
        let mut bytes = [0; 8];
        while stdout.read_exact(&mut bytes).is_ok() {
            let event = decode(bytes);
            if event.event_type() == EventType::KEY {
                if event.value() == 0 {
                    pressed.remove(&event.code());
                } else {
                    pressed.insert(event.code());
                }
            }
            if event.event_type() != EventType::SYNCHRONIZATION {
                batch.push(event);
            } else if !batch.is_empty() {
                device.emit(&batch)?;
                batch.clear();
            }
        }
        let _ = child.wait();
        let released: Vec<InputEvent> =
            pressed.drain().map(|code| InputEvent::new(EventType::KEY.0, code, 0)).collect();
        if !released.is_empty() {
            device.emit(&released)?;
        }
        sleep(Duration::from_secs(10));
    }
}

#[cfg(test)]
mod tests {
    use evdev::{EventType, InputEvent, KeyCode};

    use super::{decode, encode};

    #[test]
    fn events_survive_the_wire() {
        let event = InputEvent::new(EventType::RELATIVE.0, 1, -42);
        let back = decode(encode(event));
        assert_eq!((back.event_type(), back.code(), back.value()), (EventType::RELATIVE, 1, -42));
        let key = decode(encode(InputEvent::new(EventType::KEY.0, KeyCode::BTN_LEFT.0, 1)));
        assert_eq!((key.code(), key.value()), (KeyCode::BTN_LEFT.0, 1));
    }
}
