# frame-tools

One Rust binary that runs on the PC (x86_64 musl) and on the Frame (aarch64 gnu). Frame-side commands called on
a PC are forwarded over `ssh` to `~/.local/bin/frame-tools` on the Frame (`frame::forward`). While the 6 GHz adapter
is up, `Config::frame` sends SSH over it (`HostName` plus `HostKeyAlias`): the Frame's router Wi-Fi crawls while it
hosts the 6 GHz network.

## Layout

One folder per command (`android/`, `pc/`, `mirror/`, `beat_saber/`, `heart_rate/`), plus:

- `utils/`: code any area uses. `host.rs` runs commands locally or over SSH (`sudo` falls back to `pkexec` without
  a TTY, `systemctl` and `install_unit` act on user units), `web.rs` downloads and GitHub releases, `files.rs`
  TOML/JSON edits and file helpers, `flatpak.rs`. Look here before writing a helper.
- `config.rs`: `~/.config/frame-tools/config.toml` (mode 600); `sync_to_frame` copies the PCs to the Frame's config.
- `frame/`: setup, forwarding to the Frame, `steam.rs` (shortcuts through the client's CEF debugger on 127.0.0.1:8080).
- `android/`: APKs through Lepton containers (`lepton.rs`).
- `pc/`: one Sunshine instance per monitor (`capture=kwin`, port 47989 + 100 per monitor, `stream_audio =
  disabled`), KDE monitors (`monitors.rs`, their layout is kept in each screen's `bounds`), Lan Mouse, the PC's Steam client (`steam.rs`: shortcuts.vdf and
  config.vdf, edited while Steam is closed).
- `wayvr/`: WayVR install and unit (enabled with `gamescope-session.service`), its IPC (`ipc.rs`), the watch layout
  (`watch.rs`) and its saved window state (`state.rs`: the phone follows the head; PC screens are `Anchored` at their
  monitor layout around the anchor, so grabbing one moves them all). Moonlight hard-codes its Wayland app id, so
  `assets/moonlight-app-id.c` (`moonlight-app-id.so` in the release, preloaded into its sandbox) swaps in
  `FRAME_TOOLS_APP_ID` per screen, which gives each panel a fixed `wayvr/app/` name in the saved state.
- `mirror/`: Moonlight and RustDesk panels as WayVR processes. `sources.rs` runs as `frame-tools-mirror.service`
  next to WayVR and opens a panel when its PC or phone answers on its port, and closes it when it stops.
  `input.rs`: `mirror grab` on the Frame
  grabs physical devices with `KEY_A` or `REL_X` and streams 8-byte little-endian events to stdout;
  `frame-tools-input.service` on the PC reads them over ssh into a uinput device (Sunshine's udev rule opens
  `/dev/uinput`), and Lan Mouse carries them to the other PCs at the screen edges.
- `beat_saber/`: native copy in `BSManager/BSInstances/<version>` through DaVarga's bs-arm64 (`bs_arm64.rs`), managed
  with DaVarga's BSManager fork (`bsmanager.rs`: its `install.sh --appimage`, downloaded on the PC and copied over).
  The Yoga mod ships `Libs/Native/yoga.dll` for x64 only, which breaks BeatLeader's UI and greys out Play; the release
  builds ARM64 and x64 ones from `.github/yoga/` and `beat-saber launch` swaps the ARM64 one in (`yoga.rs`).
  `pc.rs` plays that instance on a PC: `frame-tools-beat-saber.service` mounts the Frame's `BSManager` folder with
  sshfs next to Steam's folder (so a Flatpak Steam sees it), and a folder of symlinks into it stands in for the game,
  with bs-arm64's `.bs-arm64/backup` x64 files (not its managed `Libs`, which mods update), without its
  `.bs-arm64/added` ones, and with the x64 yoga. It sits at the PC Steam's `steamapps/common/Beat Saber` with the
  Frame's `appmanifest_620980.acf` (a pinned beta, so Steam never updates through the symlinks), so the Frame offers
  to stream Beat Saber from the PC; a non-Steam shortcut is never offered. Its launch options start a copy
  of frame-tools that rebuilds that folder, writes SteamVR as the OpenXR runtime, starts SteamVR and waits for the Frame to connect to it (Steam only
  starts the game for a VR stream, and Proton sets up OpenXR only when SteamVR runs; setup also opens ufw for Steam streaming and
  vrlink, UDP 10400), copies the player files in and out of the Proton
  prefix (the game replaces them, so no symlinks), and holds `.frame-tools-lock` in the instance so the Frame and a PC
  never play at once.
- `heart_rate/`: a BLE heart rate band read with `miband-heart-rate` (1zun4/miband-heart-rate, used as a library),
  shown on the WayVR watch.

## Commands

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
CROSS_CONTAINER_ENGINE=podman cross build --release --target aarch64-unknown-linux-gnu
frame-tools setup --binary target/aarch64-unknown-linux-gnu/release/frame-tools
```

libdbus (BlueZ, through bluest and bluer) is built from source (`dbus/vendored`); the musl build needs
`musl-gcc`.

## Gotchas

- WayVR needs `LD_PRELOAD=/opt/steamvr/bin/linuxarm64/libopenvr_api.so`; its bundled OpenVR looks for `linux64`.
- WayVR must not start SteamVR: if it wins the race at boot, it owns vrserver, gamescope's OpenVR backend never
  attaches and the headset shows only the empty blue void. The unit waits for `vrcompositor` before starting.
- WayVR names window overlays after the Wayland app id (`mirror::overlay_name`); a second window with the same id gets
  a throwaway `wayvr/volatile/` name that the saved state cannot address. sdl2-compat maps both
  `SDL_VIDEO_WAYLAND_WMCLASS` and `SDL_VIDEO_X11_WMCLASS` to `SDL_APP_ID`, so the preload rewrites both.
- `flatpak run` moves the app into its own scope; panels pass `--die-with-parent` so they end with WayVR.
- Moonlight on the Frame runs with `mdns=false`; Moonlight's `pair` never exits and is killed once `srvcert` shows
  up in its config.
- The Frame sleeps when idle and WayVR then renders about once a second, so OpenVR overlays of new windows appear late.
- frame-tools installs bs-arm64 the way that BSManager fork does: release unpacked in `BSManager/cache/bs-arm64`,
  recorded in `.bs-arm64/bsm-release.json`, same prefix and Proton. BSManager's ARM64 tab, Play button and BSIPA
  re-apply then treat the instance as their own. Steam's own Beat Saber (620980) starts the instance through its
  launch options (`beat-saber launch <instance> %command%`); `launch` ignores Steam's command.
- The watch is WayVR's own `watch.xml` of `wayvr::VERSION` (cached in `~/.cache/frame-tools`) plus
  `assets/wayvr/watch.xml`, written to `~/.config/wayvr/theme/gui/`. Never put it inside `devices_root` (WayVR
  rebuilds its children). `::ShellExec` runs with WayVR's environment, so the button uses the absolute binary path.
- Headless WayVR starts with no window set shown, and saved window state only applies to windows of the shown set.
  Floating windows follow WayVR's anchor, which starts at the playspace origin on the floor; only ShowHide moves it in
  front of the head. `Ipc::summon` hides every set and runs ShowHide: `mirror run` calls it when it starts (then hides
  `kbd`, which set 0 may hold) and when a PC turns on, as do the watch button and `wayvr::open`. WayVR rewrites
  `zz-saved-state.json5`, so it is only edited while WayVR is stopped.
- RustDesk opens the session window at the size in its own `wm_RemoteDesktop`; fullscreen there made the phone a
  desktop-sized panel, so `phone::command` resets it before every start.
- bluest calls `block_in_place`: the heart rate reader needs tokio's multi-thread runtime.

## agent-usage

- Every commit made with an AI model adds its own file to `.agent-usage/`, recorded from the session logs of that
  commit. Never edit or delete an existing file.
- Every struct, enum, trait or free function a model wrote carries `@agent <model>` as the last tag of its doc
  comment, naming the model that writes it. No other doc: `/// @agent claude-opus-5-5` on its own.
- A model that later changes a function's logic adds its own tag; several models get one tag each, oldest first.
  Renames, imports, formatting and moves add none. Tags move with the code.
- Model ids as the provider names them, without provider prefix: `claude-opus-5-5`, `gpt-5.6-sol`.
- Code people wrote with AI only assisting gets no tag. Code taken from elsewhere keeps the tags it had there.

```sh
agent-usage record <session log or folder> --from <first call of this change> --change "<commit subject>"
agent-usage check --base origin/main
```
