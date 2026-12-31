# Device Hub

[Українська](README.md) | English

A single Windows 11 application meant to replace Razer Synapse, the AULA software, HeyMelody, Enco Widget and an AutoHotkey script. It is for personal use only: no publishing, updates, telemetry or accounts.

## Current status

Stage 0 (environment) is complete. The code of stages 1 (diagnostics) and 2 (window, tray, taskbar block) is written and tested in simulation, the check on real devices is still ahead. For now the program only reads: it will start changing device settings in stage 3. Stages and their completion criteria: [docs/PLAN.md](docs/PLAN.md) (in Ukrainian).

## Devices

| Device | Connection | Planned |
|---|---|---|
| Razer DeathAdder V2 X HyperSpeed mouse | 2.4 GHz dongle | battery, DPI, polling rate, sleep, button mapping |
| OPPO Enco Air2 Pro earbuds (model to be confirmed) | Bluetooth | connection, battery, noise cancellation, equalizer, gestures |
| AULA S75 Pro keyboard | cable, partly dongle | lighting, key bindings, macros, screen, knob |

Full list: [docs/FUNCTIONS.md](docs/FUNCTIONS.md) (in Ukrainian).

## Build requirements

- Windows 11 x64 with WebView2
- Rust stable `x86_64-pc-windows-msvc` via rustup: `rust-toolchain.toml` selects the toolchain, rustfmt and clippy
- Build Tools for Visual Studio 2022: the MSVC x64/x86 component and the Windows 11 SDK
- Node.js 22 LTS and npm
- Git
- uv, only for helper scripts in Python 3.12

## Running

Run the commands from the project root.

```powershell
npm install
```

```powershell
npm run tauri dev
```

The first build takes longer because all dependencies are compiled. In development the interface is served at `http://localhost:1420`, so that port must be free.

A finished executable without an installer:

```powershell
npm run tauri build
```

Output: `target/release/device-hub.exe`.

## The program

- **Window:** device pages and settings. A closed window is destroyed and takes no memory, the program keeps running in the background.
- **Taskbar block:** battery of the earbuds and the mouse. A click opens the card, a right click opens the menu, dragging moves it. It hides under a full screen program. It works on the main monitor with a horizontal taskbar.
- **Tray:** a click opens the window, a right click opens the menu. The menu is the only way to quit.
- **Notifications:** low battery, once per threshold.
- **Settings:** theme (same as system, light, dark), language, start with Windows, the block, battery thresholds. They are stored in `%APPDATA%\DeviceHub\settings.json` with a backup next to it. The `HUB_DATA_DIR` variable sets another folder.

A second copy does not start, it shows the window of the first one. The `--hidden` key starts the program without a window, autostart uses it.

## Diagnostics

The state of the three devices in the terminal. Both commands only read:

```powershell
cargo run -p hub-cli -- status
```

```powershell
cargo run -p hub-cli -- probe
```

`probe` also prints the exchange log: `?` is a query, `<` a reply, `!` a write (there must be none). A long run of zeros is shortened: `00*80`. The `--lang en` option switches the language.

## Simulation

Everything works without the devices too. When `HUB_SIM` is set, the real devices are out of reach, and those missing from the list count as absent:

```powershell
$env:HUB_SIM = 'mouse,keyboard,buds'
```

A state can follow a colon: `ready`, `low` (low battery), `asleep`, `absent`, `busy` (channel taken). For example, `mouse:asleep,buds:low`. `none` means no devices at all. A mistake in the list stops the program. In the window the simulated states can be changed on the settings page. The simulation has its own settings and does not touch Windows autostart. To return to the real devices:

```powershell
Remove-Item Env:HUB_SIM
```

## Checks

All of these must pass before every commit:

```powershell
cargo test --workspace
```

```powershell
cargo clippy --workspace --all-targets -- -D warnings
```

```powershell
cargo fmt --check
```

```powershell
npm run typecheck --workspace ui
```

```powershell
npm test --workspace ui
```

## Structure

| Path | Contents |
|---|---|
| `crates/hub-core` | shared model: device, state, battery, capabilities, events, profiles |
| `crates/dev-razer`, `dev-oppo`, `dev-aula` | mouse, earbuds, keyboard |
| `crates/hub-actions` | hotkeys, knob, screenshot, virtual desktops |
| `crates/hub-cli` | command-line diagnostics |
| `app` | the program: Tauri window, tray, taskbar block, notifications |
| `ui` | interface: React, TypeScript, Tailwind CSS |
| `locales` | every text of the program in Ukrainian and English, shared by Rust and TypeScript |
| `scripts` | helper scripts in Python |
| `vendor` | borrowed sources at pinned commits |
| `design` | HTML interface mockups, the chosen one is `device-hub.html` |
| `docs` | functions, protocols, plan, design, rules for unattended work |

`hub-actions` is still empty.

## Device safety

- Read first, write later. The first write of every new command type requires the owner's consent.
- Firmware, bootloader, erase and unknown commands are never used.
- Keyboard memory wears out, so it is written only on an explicit action by the owner and only when the data has changed.

All rules: [CLAUDE.md](CLAUDE.md). Protocol facts: [docs/PROTOCOLS.md](docs/PROTOCOLS.md) (both in Ukrainian).

## Licenses

Borrowed code lives in `vendor/` with its own licenses (GPL, MIT, 0BSD). Sources and commits: [vendor/README.md](vendor/README.md) (in Ukrainian).
