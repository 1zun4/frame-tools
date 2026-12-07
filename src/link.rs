use std::fmt::{self, Display, Formatter};
use std::fs;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use clap::{Args, ValueEnum};
use cliclack::{intro, log, note, outro, spinner};

use crate::config::Config;
use crate::pc::sound;
use crate::utils::host::{Host, Run, secret};

const DONGLE: &str = "PRODUCT=28de/2432/";
const DONGLE_CONNECTION: &str = "frame-tools 6 GHz";
const HOTSPOT_CONNECTION: &str = "frame-tools hotspot";

/// @agent claude-opus-5-5
#[derive(Args)]
pub struct LinkArgs {
    #[arg(value_enum, help = "Link to use; without it the fastest one that works")]
    kind: Option<Kind>,
}

/// @agent claude-opus-5-5
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Kind {
    #[value(help = "The Frame's 6 GHz access point through its USB wireless adapter")]
    Dongle,
    #[value(help = "A 5 GHz hotspot from this PC's Wi-Fi card")]
    Hotspot,
    #[value(help = "The home network")]
    Router,
}

impl Display for Kind {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Dongle => "6 GHz adapter",
            Self::Hotspot => "5 GHz hotspot",
            Self::Router => "home network",
        })
    }
}

/// @agent claude-opus-5-5
struct Addresses {
    pc: String,
    frame: String,
}

/// @agent claude-opus-5-5
pub fn link(args: LinkArgs, config: &mut Config) -> Result<()> {
    intro("Linking this PC to the Frame")?;
    let frame = config.frame();
    let kinds = args.kind.map_or_else(|| vec![Kind::Dongle, Kind::Hotspot, Kind::Router], |kind| vec![kind]);
    for kind in kinds {
        let spinner = spinner();
        spinner.start(format!("Trying the {kind}"));
        let result = match kind {
            Kind::Dongle => dongle(&frame),
            Kind::Hotspot => hotspot(&frame, config),
            Kind::Router => router(&frame),
        };
        match result {
            Ok(established) => {
                spinner.stop(format!("Linked over the {kind}"));
                let rtt = ping(&established.frame).unwrap_or_default();
                note("Link", format!("This PC: {}\nFrame:   {}\nPing:    {rtt}", established.pc, established.frame))?;
                if let Some(pc) = config.pcs.iter_mut().find(|pc| Host::new(&pc.host) == Host::Local) {
                    pc.address.clone_from(&established.pc);
                    sound::install(&Host::Local, &established.frame)?;
                }
                config.save()?;
                config.sync_to_frame()?;
                outro(format!("Screens stream over the {kind}"))?;
                return Ok(());
            }
            Err(error) => spinner.error(format!("{kind}: {error:#}")),
        }
    }
    bail!("no link to the Frame works")
}

/// @agent claude-opus-5-5
fn dongle_interface() -> Option<String> {
    fs::read_dir("/sys/class/net").ok()?.flatten().find_map(|entry| {
        let uevent = fs::read_to_string(entry.path().join("device/uevent")).ok()?;
        uevent.lines().any(|line| line.starts_with(DONGLE)).then(|| entry.file_name().to_string_lossy().into_owned())
    })
}

/// @agent claude-opus-5-5
fn country() -> Result<String> {
    let text = Command::new("iw").args(["reg", "get"]).text()?;
    text.lines()
        .find_map(|line| line.strip_prefix("country "))
        .and_then(|rest| rest.split(':').next())
        .map(str::to_owned)
        .context("iw reg get shows no country")
}

/// @agent claude-opus-5-5
fn hostapd_value<'a>(conf: &'a str, key: &str) -> Option<&'a str> {
    conf.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
}

/// @agent claude-opus-5-5
fn ipv4(interface: &str) -> Result<String> {
    let text = Command::new("ip").args(["-4", "-o", "addr", "show", "dev", interface]).text()?;
    text.split_whitespace()
        .skip_while(|word| *word != "inet")
        .nth(1)
        .and_then(|cidr| cidr.split('/').next())
        .map(str::to_owned)
        .with_context(|| format!("{interface} has no IPv4 address"))
}

/// @agent claude-opus-5-5
fn dongle(frame: &Host) -> Result<Addresses> {
    let interface = dongle_interface().context("the Steam Frame wireless adapter is not plugged in")?;
    let country = country()?;
    ensure!(country != "00", "no Wi-Fi country is set, 6 GHz stays off; set yours, e.g. sudo iw reg set DE");
    let conf =
        frame.read("/var/run/softap_hostapd.conf").context("the Frame runs no 6 GHz access point, is it awake?")?;
    let ssid = hostapd_value(&conf, "ssid").context("the Frame's access point has no name")?;
    let password = hostapd_value(&conf, "sae_password")
        .or_else(|| hostapd_value(&conf, "wpa_passphrase"))
        .context("the Frame's access point has no password")?;
    let channel = hostapd_value(&conf, "channel").unwrap_or("37");

    let _ = Command::new("nmcli").args(["connection", "delete", DONGLE_CONNECTION]).succeeds();
    Command::new("nmcli")
        .args(["connection", "add", "type", "wifi", "con-name", DONGLE_CONNECTION, "ifname", &interface, "ssid", ssid])
        .args(["802-11-wireless.hidden", "yes", "802-11-wireless.band", "6GHz", "802-11-wireless.channel", channel])
        .args(["802-11-wireless.powersave", "2"])
        .args(["802-11-wireless-security.key-mgmt", "sae", "802-11-wireless-security.psk", password])
        .args(["802-11-wireless-security.pmf", "required"])
        .args(["ipv4.never-default", "yes", "ipv6.method", "disabled", "connection.autoconnect", "yes"])
        .text()?;
    Command::new("nmcli").args(["--wait", "60", "connection", "up", DONGLE_CONNECTION]).text()?;
    let pc = ipv4(&interface)?;
    let frame = dongle_gateway(&interface).context("the 6 GHz link has no address")?;
    ensure!(ping(&frame).is_ok(), "joined {ssid}, but the Frame does not answer on {frame}");
    Ok(Addresses { pc, frame })
}

/// @agent claude-opus-5-5
fn dongle_gateway(interface: &str) -> Option<String> {
    ipv4(interface).ok()?;
    let gateway = Command::new("nmcli").args(["-g", "IP4.GATEWAY", "device", "show", interface]).text().ok()?;
    let gateway = gateway.trim();
    Some(if gateway.is_empty() { "10.35.78.1".to_owned() } else { gateway.to_owned() })
}

/// @agent claude-opus-5-5
pub fn dongle_address() -> Option<String> {
    dongle_interface().and_then(|interface| dongle_gateway(&interface))
}

/// @agent claude-opus-5-5
pub fn ssh_address(frame: &Host) -> Result<String> {
    let connection = frame.shell("echo $SSH_CONNECTION").text()?;
    connection.split_whitespace().nth(2).map(str::to_owned).context("the Frame does not answer over SSH")
}

/// @agent claude-opus-5-5
pub fn frame_address(host: &Host, frame: &Host) -> Result<String> {
    if *host == Host::Local
        && let Some(gateway) = dongle_address()
    {
        return Ok(gateway);
    }
    ssh_address(frame)
}

/// @agent claude-opus-5-5
fn wifi_card() -> Result<String> {
    let dongle = dongle_interface();
    let devices = Command::new("nmcli").args(["-t", "-f", "DEVICE,TYPE", "device"]).text()?;
    devices
        .lines()
        .filter_map(|line| line.strip_suffix(":wifi"))
        .filter(|device| Some(*device) != dongle.as_deref())
        .find(|device| {
            Command::new("nmcli")
                .args(["-g", "WIFI-PROPERTIES.AP,WIFI-PROPERTIES.5GHZ", "device", "show", device])
                .text()
                .is_ok_and(|properties| properties.lines().all(|value| value.trim() == "yes"))
        })
        .map(str::to_owned)
        .context("this PC has no Wi-Fi card that can host a 5 GHz network")
}

/// @agent claude-opus-5-5
fn hotspot(frame: &Host, config: &mut Config) -> Result<Addresses> {
    let interface = wifi_card()?;
    let ssid = format!("frame-tools-{}", Command::new("hostname").text()?.trim());
    if config.hotspot_password.is_empty() {
        config.hotspot_password = secret()?;
        config.save()?;
    }
    let password = config.hotspot_password.clone();
    let _ = Command::new("nmcli").args(["connection", "delete", HOTSPOT_CONNECTION]).succeeds();
    Command::new("nmcli")
        .args([
            "connection",
            "add",
            "type",
            "wifi",
            "con-name",
            HOTSPOT_CONNECTION,
            "ifname",
            &interface,
            "ssid",
            &ssid,
        ])
        .args(["802-11-wireless.mode", "ap", "802-11-wireless.band", "a", "802-11-wireless.channel", "36"])
        .args(["802-11-wireless.channel-width", "80mhz", "wifi-sec.key-mgmt", "wpa-psk", "wifi-sec.psk", &password])
        .args(["ipv4.method", "shared", "ipv6.method", "disabled", "connection.autoconnect", "yes"])
        .text()?;
    Command::new("nmcli").args(["--wait", "30", "connection", "up", HOTSPOT_CONNECTION]).text()?;
    let pc = ipv4(&interface)?;

    let joined =
        frame.command("nmcli", ["--wait", "45", "device", "wifi", "connect", &ssid, "password", &password]).text();
    if let Err(error) = joined {
        log::warning(format!(
            "The Frame did not join on its own ({error:#}). On the headset, join the Wi-Fi \"{ssid}\" with password {password}"
        ))?;
    }
    let started = Instant::now();
    let frame_address = loop {
        let leases = Command::new("ip").args(["-4", "neigh", "show", "dev", &interface]).text()?;
        if let Some(address) = leases.lines().find_map(|line| line.split_whitespace().next()) {
            break address.to_owned();
        }
        ensure!(started.elapsed().as_secs() < 180, "the Frame did not join {ssid}");
        sleep(Duration::from_secs(3));
    };
    Ok(Addresses { pc, frame: frame_address })
}

/// @agent claude-opus-5-5
fn router(frame: &Host) -> Result<Addresses> {
    let frame_address = ssh_address(frame)?;
    let route = Command::new("ip").args(["-o", "route", "get", &frame_address]).text()?;
    let field = |key: &str| {
        let mut words = route.split_whitespace();
        words.find(|word| *word == key).and_then(|_| words.next()).map(str::to_owned)
    };
    let device = field("dev").unwrap_or_default();
    if device.starts_with("tailscale") || device.starts_with("tun") || device.starts_with("wg") {
        bail!(
            "traffic to the Frame ({frame_address}) goes through {device}; stop accepting subnet routes: sudo tailscale set --accept-routes=false"
        );
    }
    Ok(Addresses { pc: field("src").context("no route to the Frame")?, frame: frame_address })
}

/// @agent claude-opus-5-5
fn ping(address: &str) -> Result<String> {
    let text = Command::new("ping").args(["-c", "5", "-i", "0.2", "-W", "2", address]).text()?;
    let summary = text.lines().find(|line| line.contains("min/avg/max")).context("no ping summary")?;
    let average = summary.split('=').nth(1).and_then(|values| values.split('/').nth(1)).context("no average")?;
    Ok(format!("{} ms", average.trim()))
}

#[cfg(test)]
mod tests {
    use super::hostapd_value;

    #[test]
    fn reads_hostapd_values() {
        let conf = "ssid=frame_D8F62E51\nchannel=37\nwpa_passphrase=abc=def\nsae_password=xyz\n";
        assert_eq!(hostapd_value(conf, "ssid"), Some("frame_D8F62E51"));
        assert_eq!(hostapd_value(conf, "wpa_passphrase"), Some("abc=def"));
        assert_eq!(hostapd_value(conf, "sae_password"), Some("xyz"));
        assert_eq!(hostapd_value(conf, "country_code"), None);
    }
}
