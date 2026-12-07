# Steam Frame Tools

Sets up a Steam Frame and the Linux PCs around it over SSH: Android apps that keep their logins, PC monitors and
the phone as panels in VR, and modded Beat Saber running natively.

<a href="https://1zun4.github.io/frame-tools/ai-usage/">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://1zun4.github.io/frame-tools/ai-usage-dark.svg">
    <img alt="AI models used in Steam Frame Tools and their cost" src="https://1zun4.github.io/frame-tools/ai-usage-light.svg">
  </picture>
</a>

## Install

On the PC, with SSH access to the Frame as `steamos@frame`:

```sh
curl -fsSLo ~/.local/bin/frame-tools https://github.com/1zun4/frame-tools/releases/latest/download/frame-tools-x86_64-unknown-linux-musl
chmod +x ~/.local/bin/frame-tools
frame-tools setup
```

`setup` installs frame-tools on the Frame too. PC streaming needs KDE Plasma on Wayland.

## Use

| Command | What it does |
| --- | --- |
| `frame-tools link` | Connects the PC to the Frame: 6 GHz adapter, then a 5 GHz hotspot, then the home network |
| `frame-tools android add <apk>` | Adds an Android app to the Steam library; APKs dropped into `~/.local/share/Steam/lepton-apps/inbox` on the Frame are added too |
| `frame-tools pc add [ssh-host]` | Streams every monitor of a PC and shares one mouse between the PCs |
| `frame-tools phone pair <ip> --password <pw>` | Shows the phone through RustDesk, in front of you and a bit lower, while it shares its screen |
| `frame-tools mirror start` | Opens the panels once; after that a PC's screens open when it turns on, close while a game runs, and the screen button on the watch shows or hides them. A PC's screens hang together the way its monitors are arranged and move as one. A mouse and keyboard plugged into the Frame drive the PCs |
| `frame-tools beat-saber install` | Copies your modded Beat Saber; Beat Saber in the Steam library then starts it natively |
| `frame-tools beat-saber manage` | Opens BSManager in the Frame to add mods, maps, sabers and playlists |
| `frame-tools beat-saber pc` | Plays the Frame's Beat Saber with its mods, maps and scores on this PC, streamed to the Frame by Steam; the game and its data stay on the Frame |
| `frame-tools heart-rate start` | Shows the heart rate of a Bluetooth band (heart rate broadcast on) on the WayVR watch |
| `frame-tools doctor` | Checks the Frame, the link and the PCs |

## License

[MIT](LICENSE)
