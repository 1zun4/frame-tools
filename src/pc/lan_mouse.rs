use std::fmt::Write as _;

use anyhow::{Context, Result};
use cliclack::log;

use crate::config::Pc;
use crate::utils::host::{Host, Run};

const PORT: u16 = 4242;

/// @agent claude-opus-5-5
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// @agent claude-opus-5-5
pub fn in_a_row(count: usize) -> Vec<Vec<(Side, usize)>> {
    (0..count)
        .map(|index| {
            let mut sides = Vec::new();
            if index > 0 {
                sides.push((Side::Left, index - 1));
            }
            if index + 1 < count {
                sides.push((Side::Right, index + 1));
            }
            sides
        })
        .collect()
}

/// @agent claude-opus-5-5
pub fn fingerprint(host: &Host) -> Result<String> {
    host.shell(
        "pem=\"${XDG_CONFIG_HOME:-$HOME/.config}/lan-mouse/lan-mouse.pem\"; \
         test -s \"$pem\" || timeout 5 lan-mouse daemon >/dev/null 2>&1; \
         openssl x509 -in \"$pem\" -noout -fingerprint -sha256",
    )
    .text()
    .map(|text| parse_fingerprint(&text))?
    .with_context(|| format!("Lan Mouse on {host} has no certificate yet"))
}

/// @agent claude-opus-5-5
fn parse_fingerprint(openssl: &str) -> Option<String> {
    openssl.trim().split_once('=').map(|(_, hex)| hex.to_lowercase())
}

/// @agent claude-opus-5-5
fn config(
    pcs: &[Pc],
    index: usize,
    lan_addresses: &[String],
    fingerprints: &[String],
    sides: &[(Side, usize)],
) -> String {
    let mut text = format!("port = {PORT}\n");
    for &(side, other) in sides {
        let _ = write!(
            text,
            "\n[[clients]]\nposition = \"{}\"\nhostname = \"{}\"\nips = [\"{}\"]\nport = {PORT}\nactivate_on_startup = true\n",
            side.name(),
            pcs[other].name,
            lan_addresses[other]
        );
    }
    text.push_str("\n[authorized_fingerprints]\n");
    for (other, pc) in pcs.iter().enumerate().filter(|&(other, _)| other != index) {
        let _ = writeln!(text, "\"{}\" = \"{}\"", fingerprints[other], pc.name);
    }
    text
}

/// @agent claude-opus-5-5
pub fn open_firewall(pcs: &[Pc], lan_addresses: &[String]) -> Result<()> {
    for (index, pc) in pcs.iter().enumerate() {
        let host = Host::new(&pc.host);
        if !host.command("systemctl", ["is-active", "--quiet", "ufw"]).succeeds() {
            continue;
        }
        let rules: Vec<String> = lan_addresses
            .iter()
            .enumerate()
            .filter(|&(other, _)| other != index)
            .map(|(_, address)| format!("ufw allow from {address} to any port {PORT} proto udp"))
            .collect();
        if let Err(error) = host.sudo(&rules.join(" && ")) {
            log::warning(format!("The firewall stays closed, {error:#}"))?;
        }
    }
    Ok(())
}

/// @agent claude-opus-5-5
pub fn install(pcs: &[Pc], lan_addresses: &[String], sides: &[Vec<(Side, usize)>]) -> Result<()> {
    let hosts: Vec<Host> = pcs.iter().map(|pc| Host::new(&pc.host)).collect();
    let fingerprints = hosts.iter().map(fingerprint).collect::<Result<Vec<_>>>()?;
    for (index, host) in hosts.iter().enumerate() {
        let text = config(pcs, index, lan_addresses, &fingerprints, &sides[index]);
        host.write(".config/lan-mouse/config.toml", text.as_bytes())?;
        host.systemctl(&["enable", "lan-mouse.service"]).run()?;
        host.systemctl(&["restart", "lan-mouse.service"]).run()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{config, in_a_row, parse_fingerprint};
    use crate::config::Pc;

    fn pc(name: &str) -> Pc {
        Pc { name: name.to_owned(), host: name.to_owned(), address: String::new(), screens: Vec::new() }
    }

    #[test]
    fn middle_pc_knows_both_neighbors() {
        let pcs = [pc("left"), pc("middle"), pc("right")];
        let addresses = ["10.0.0.1", "10.0.0.2", "10.0.0.3"].map(str::to_owned);
        let prints = ["aa", "bb", "cc"].map(str::to_owned);
        let text = config(&pcs, 1, &addresses, &prints, &in_a_row(3)[1]);
        let parsed: toml::Value = toml::from_str(&text).expect("valid toml");
        let clients = parsed["clients"].as_array().expect("clients");
        assert_eq!(clients.len(), 2);
        assert_eq!(clients[0]["position"].as_str(), Some("left"));
        assert_eq!(clients[0]["ips"][0].as_str(), Some("10.0.0.1"));
        assert_eq!(clients[1]["position"].as_str(), Some("right"));
        assert_eq!(parsed["authorized_fingerprints"]["cc"].as_str(), Some("right"));
        assert!(parsed["authorized_fingerprints"].get("bb").is_none());
    }

    #[test]
    fn reads_openssl_fingerprints() {
        assert_eq!(parse_fingerprint("sha256 Fingerprint=AB:CD:01\n").as_deref(), Some("ab:cd:01"));
    }
}
