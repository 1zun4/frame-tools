use std::env;
use std::fmt::{self, Display, Formatter};
use std::fs::File;
use std::io::{IsTerminal, Read, Write, stdin};
use std::iter::once;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

/// @agent claude-opus-5-5
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Host {
    Local,
    Ssh { target: String, address: Option<String> },
}

impl Host {
    pub fn new(target: &str) -> Self {
        match target {
            "" | "local" | "localhost" => Self::Local,
            _ => Self::Ssh { target: target.to_owned(), address: None },
        }
    }

    pub fn via(self, address: String) -> Self {
        match self {
            Self::Ssh { target, .. } => Self::Ssh { target, address: Some(address) },
            Self::Local => Self::Local,
        }
    }

    fn ssh_options(&self) -> Vec<String> {
        match self {
            Self::Ssh { target, address: Some(address) } => {
                let alias = target.rsplit('@').next().unwrap_or(target);
                vec!["-o".to_owned(), format!("HostName={address}"), "-o".to_owned(), format!("HostKeyAlias={alias}")]
            }
            _ => Vec::new(),
        }
    }

    pub fn shell(&self, script: &str) -> Command {
        match self {
            Self::Local => {
                let mut command = Command::new("sh");
                command.args(["-c", script]).current_dir(home());
                command
            }
            Self::Ssh { target, .. } => {
                let mut command = Command::new("ssh");
                command.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=10"]).args(self.ssh_options());
                command.args([target, "--", script]);
                command
            }
        }
    }

    pub fn terminal(&self, script: &str) -> Command {
        match self {
            Self::Local => self.shell(script),
            Self::Ssh { target, .. } => {
                let mut command = Command::new("ssh");
                let tty = if stdin().is_terminal() { "-t" } else { "-T" };
                command.args([tty, "-o", "ConnectTimeout=10"]).args(self.ssh_options());
                command.args([target, "--", script]);
                command
            }
        }
    }

    pub fn command<I, S>(&self, program: &str, args: I) -> Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let words: Vec<String> = args.into_iter().map(|arg| arg.as_ref().to_owned()).collect();
        match self {
            Self::Local => {
                let mut command = Command::new(program);
                command.args(words).current_dir(home());
                command
            }
            Self::Ssh { .. } => self.shell(&shell_words::join(once(program.to_owned()).chain(words))),
        }
    }

    pub fn has(&self, program: &str) -> bool {
        self.shell(&format!("command -v {} >/dev/null", shell_words::quote(program))).succeeds()
    }

    pub fn systemctl(&self, args: &[&str]) -> Command {
        self.command("systemctl", once("--user").chain(args.iter().copied()))
    }

    pub fn is_active(&self, unit: &str) -> bool {
        self.systemctl(&["is-active", "--quiet", unit]).succeeds()
    }

    pub fn install_unit(&self, name: &str, contents: &str) -> Result<()> {
        self.write(&format!(".config/systemd/user/{name}"), contents.as_bytes())?;
        self.systemctl(&["daemon-reload"]).run()
    }

    pub fn sudo(&self, script: &str) -> Result<()> {
        let elevate = match (self, stdin().is_terminal()) {
            (_, true) => "sudo",
            (Self::Local, false) => "pkexec",
            (Self::Ssh { .. }, false) => "sudo -n",
        };
        self.terminal(&format!("{elevate} sh -c {}", shell_words::quote(script)))
            .run()
            .with_context(|| format!("run as root on {self}: {script}"))
    }

    pub fn read(&self, path: &str) -> Result<String> {
        self.command("cat", [path]).text()
    }

    pub fn write(&self, path: &str, contents: &[u8]) -> Result<()> {
        let quoted = shell_words::quote(path);
        let mut child = self
            .shell(&format!(
                "umask 077 && mkdir -p \"$(dirname {quoted})\" && cat > {quoted}.part && mv -f {quoted}.part {quoted}"
            ))
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("could not write {path} on {self}"))?;
        child.stdin.take().context("no stdin")?.write_all(contents)?;
        let output = child.wait_with_output()?;
        if !output.status.success() {
            bail!("could not write {path} on {self}: {}", String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(())
    }

    pub fn upload(&self, local: &Path, remote: &str) -> Result<()> {
        match self {
            Self::Local => self.command("cp", [&local.to_string_lossy(), remote]).run(),
            Self::Ssh { target, .. } => Command::new("rsync")
                .args(["-a", "--partial", "--info=progress2", "--mkpath", "-e"])
                .arg(shell_words::join(once("ssh".to_owned()).chain(self.ssh_options())))
                .arg(local)
                .arg(format!("{target}:{remote}"))
                .run(),
        }
    }
}

impl Display for Host {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Local => f.write_str("this PC"),
            Self::Ssh { target, .. } => f.write_str(target),
        }
    }
}

/// @agent claude-opus-5-5
pub trait Run {
    fn run(&mut self) -> Result<()>;
    fn text(&mut self) -> Result<String>;
    fn succeeds(&mut self) -> bool;
}

impl Run for Command {
    fn run(&mut self) -> Result<()> {
        let status = self.status().with_context(|| format!("could not start {}", describe(self)))?;
        if !status.success() {
            bail!("{} failed ({status})", describe(self));
        }
        Ok(())
    }

    fn text(&mut self) -> Result<String> {
        let output =
            self.stdin(Stdio::null()).output().with_context(|| format!("could not start {}", describe(self)))?;
        if !output.status.success() {
            bail!("{} failed: {}", describe(self), String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn succeeds(&mut self) -> bool {
        self.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}

/// @agent claude-opus-5-5
fn describe(command: &Command) -> String {
    let program = command.get_program().to_string_lossy();
    match command.get_args().last() {
        Some(script) if program == "ssh" || program == "sh" => {
            let script = script.to_string_lossy();
            script.split_whitespace().next().unwrap_or(&script).to_owned()
        }
        _ => program.into_owned(),
    }
}

/// @agent claude-opus-5-5
pub fn home() -> PathBuf {
    env::home_dir().expect("HOME is set")
}

/// @agent claude-opus-5-5
pub fn secret() -> Result<String> {
    let mut bytes = [0u8; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
