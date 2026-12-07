use std::collections::HashMap;
use std::net::{TcpStream, ToSocketAddrs};
use std::thread::sleep;
use std::time::Duration;

use anyhow::Result;

use crate::config::{Config, Pc};
use crate::frame::{self, steam};
use crate::mirror::moonlight::MOONLIGHT;
use crate::mirror::{PHONE, sizes};
use crate::pc::sunshine::Screen;
use crate::phone::{self, Phone};
use crate::utils::flatpak;
use crate::wayvr::ipc::Ipc;

/// @agent claude-opus-5-5
pub enum Source<'a> {
    Screen { pc: &'a Pc, screen: &'a Screen, size: [u32; 2] },
    Phone(&'a Phone),
}

/// @agent claude-opus-5-5
pub fn app_id(pc: &Pc, screen: &Screen) -> String {
    format!("frame-tools.{}.{}", pc.name, screen.output)
}

/// @agent claude-opus-5-5
pub fn sources(config: &Config) -> Vec<Source<'_>> {
    let screens = config.pcs.iter().flat_map(|pc| pc.screens.iter().map(move |screen| (pc, screen)));
    screens
        .zip(sizes(config))
        .map(|((pc, screen), size)| Source::Screen { pc, screen, size })
        .chain(config.phone.iter().map(Source::Phone))
        .collect()
}

impl Source<'_> {
    pub fn label(&self) -> String {
        match self {
            Source::Screen { pc, screen, .. } => format!("{} {}", pc.name, screen.output),
            Source::Phone(_) => "phone".to_owned(),
        }
    }

    pub fn is_on(&self) -> bool {
        let address = match self {
            Source::Screen { pc, screen, .. } => format!("{}:{}", pc.address, screen.port),
            Source::Phone(phone) => format!("{}:21118", phone.address),
        };
        address
            .to_socket_addrs()
            .ok()
            .and_then(|mut addresses| addresses.next())
            .is_some_and(|address| TcpStream::connect_timeout(&address, Duration::from_secs(1)).is_ok())
    }

    pub fn open(&self, ipc: &mut Ipc) -> Result<()> {
        let (app, size) = match self {
            Source::Screen { pc, screen, size } => {
                let preload = frame::release_asset("moonlight-app-id.so")?;
                (
                    [
                        &format!("--env=FRAME_TOOLS_APP_ID={}", app_id(pc, screen)),
                        &format!("--env=LD_PRELOAD={}", preload.display()),
                        &format!("--filesystem={}:ro", preload.display()),
                        MOONLIGHT,
                        "stream",
                        &format!("{}:{}", pc.address, screen.port),
                        "Desktop",
                        "--resolution",
                        &format!("{}x{}", screen.width, screen.height),
                        "--fps",
                        "60",
                        "--display-mode",
                        "windowed",
                        "--absolute-mouse",
                        "--audio-on-host",
                        "--no-quit-after",
                    ]
                    .map(str::to_owned)
                    .to_vec(),
                    *size,
                )
            }
            Source::Phone(phone) => (phone::command(phone)?, PHONE),
        };
        ipc.launch(Some(&self.label()), &flatpak::command_line(&app), size)
    }
}

/// @agent claude-opus-5-5
pub fn follow() -> Result<()> {
    let mut ipc = Ipc::connect(Duration::from_secs(15))?;
    ipc.summon()?;
    ipc.set_visible("kbd", false)?;
    let mut was_on: HashMap<String, bool> = HashMap::new();
    let mut was_playing = false;
    loop {
        let config = Config::load()?;
        let open = ipc.processes()?;
        let playing = steam::is_game_running();
        if playing != was_playing {
            println!("{}", if playing { "A game started, closing the panels" } else { "The game ended" });
            was_playing = playing;
        }
        for source in sources(&config) {
            let label = source.label();
            let on = !playing && source.is_on();
            let before = was_on.insert(label.clone(), on).unwrap_or(false);
            let process = open.iter().find(|process| process.label.as_deref() == Some(label.as_str()));
            match (on, before, process) {
                (true, false, None) => {
                    println!("{label} is on, opening its panel");
                    if let Err(error) = source.open(&mut ipc) {
                        println!("{label}: {error:#}");
                    } else if matches!(source, Source::Screen { .. }) {
                        ipc.summon()?;
                    }
                }
                (false, _, Some(process)) => {
                    println!("{label} is off, closing its panel");
                    ipc.terminate(process.handle)?;
                }
                _ => {}
            }
        }
        sleep(Duration::from_secs(5));
    }
}
