# Device Hub

English | [Українська](README.uk.md)

One Windows 11 program instead of several vendor ones: a Razer mouse, OPPO earbuds and AULA, Razer and Logitech keyboards in a single window, with a shared look and battery levels right on the taskbar. No accounts, ads or telemetry: the program goes online only when you press "Check for updates" or "Update".

![Home page](docs/images/en/devices.png)

> **Status: early version.** The features below are written and tested with simulated devices. On real devices, only what the table lists has been tested, on one unit of each. The program marks actions you have not confirmed yet as unverified and asks before the first write.

## Supported devices

| Device | Connection | Tested on the device |
|---|---|---|
| Razer DeathAdder V2 X HyperSpeed mouse | 2.4 GHz dongle; battery level only over Bluetooth | over the dongle: settings, buttons, launching a program |
| OPPO Enco Air2 Pro earbuds | Bluetooth | settings, find sound |
| AULA S75 Pro keyboard | cable or 2.4 GHz dongle; battery level only over Bluetooth | over the cable: effects, key colours, both key layers, macros, sleep time, clock; over the dongle the keyboard accepts the same writes; screen pictures and reset not yet |
| Razer Huntsman Mini keyboard (`1532:0257`, Japanese `1532:0269`) | cable | **Not tested on a real device** |
| Logitech K235 keyboard, read only | its Nano or Unifying receiver | **Not tested on a real device** |

The last two are written from open sources, and nobody has tried them with this program yet. If you have one, please write in [Issues](https://github.com/NIKON942/device-hub/issues) what works and what does not. They appear in the window only while connected.

Other models are not supported, even similar ones, such as the Huntsman Mini Analog. If you have another Logitech keyboard, `hub-cli probe` prints its name and ID without the serial number: add them to your Issue.

## Features

**Mouse**
- assign seven buttons: clicks, key combinations, media, DPI
- up to five DPI stages, X and Y separately
- polling rate, sleep time, low battery threshold
- macros and launching programs with a button: the mouse sends F13-F24 and the running program does the rest (macros not tested on the mouse yet)
- restore the buttons as they were before the first change

![Mouse](docs/images/en/mouse.png)

**Earbuds**
- connect and disconnect, send Windows sound to them
- noise mode, and the modes a long press switches between
- equalizer, gestures, pause when taken out, low latency (experimental)
- find by a loud sound, with a safeguard: it will not start while an earbud is worn
- hotkeys for connecting and for the noise mode, not set by default

![Earbuds](docs/images/en/buds.png)

**AULA S75 Pro keyboard**
- 19 lighting effects with an animated preview, brightness, speed, colour, direction
- a separate colour for every key
- key assignments in the base layer and with Fn: keys, media, mouse clicks
- shows the assignments, colours and effect already in the keyboard, including those set by another program, and checks them after writing
- macros: record key presses, edit steps and pauses, repeat them, assign them to a key
- a picture or GIF on the keyboard screen: cropping, preview, size and write progress; the screen clock set from the computer (the clock works, pictures not tested on the keyboard yet)
- a library of pictures and GIFs for the screen: each keeps its cropping, all files stay on the computer
- shows the real key colours as they are right now, over the cable (not tested on the keyboard yet)
- turns the side lighting on and off (tested over the cable)
- live lighting: to music, five animations, keys off with the display and while locked; does not wear the memory, needs the cable and the program running (the keyboard accepts it, how it looks not checked yet)
- blocks Alt + F4 or Win and Alt + Tab, changes the sleep time and the double-press protection (only the sleep time tested on the keyboard)
- saves everything from the keyboard to a file and opens it as a preview, resets the keyboard to factory state after a separate confirmation (reset not tested yet)
- wheel actions: volume, screenshot, tracks, virtual desktops, arrow keys, horizontal and vertical scrolling (vertical not tested with the real wheel yet); off by default
- lighting and assignments are only a preview until you press "Apply", to spare the keyboard's memory

**Razer Huntsman Mini keyboard** (not tested on a real device)
- firmware version, brightness, game mode
- seven lighting modes: static, breathing, spectrum, wave, reactive, starlight, off
- a separate colour for every key, until the keyboard is unplugged; the picture shows only the US layout, without the extra European and Japanese keys
- the keyboard does not report its lighting, so the program shows the last thing it wrote; keys cannot be reassigned in the keyboard's memory

**Logitech K235 keyboard** (not tested on a real device)
- name, firmware and battery level, if the keyboard reports it; the program changes nothing in it or in the receiver

![Keyboard lighting](docs/images/en/keyboard.png)

![Key assignments](docs/images/en/keys.png)

**Program**
- several devices of one kind at the same time, for example two keyboards: each has its own page, consents and saved data
- a taskbar block with the battery of each earbud, the mouse and the keyboards (over the cable only its icon, since the keyboard does not report the level then), a tray icon, low battery notifications
- with the [Smooth](https://github.com/fursonek/smooth) taskbar the block becomes an island of its own in a free place of that bar
- a popup where you choose the devices, their order, data and buttons; only battery levels by default
- three light and three dark themes, chosen separately for light and dark Windows, plus your own themes with a live preview and a warning about poor contrast
- Ukrainian and English, switched without a restart
- keyboard control: Tab, arrows, Ctrl + 1-9 for pages, Ctrl + Tab for tabs, Ctrl + ↓ and ↑ for settings
- the side panel width can be changed and is remembered

![Popup](docs/images/en/popup.png)

![Themes](docs/images/en/themes.png)

All screenshots were taken with simulated devices.

## Installation

Download one of the two files from [Releases](https://github.com/NIKON942/device-hub/releases/latest). It is the same program:

| File | What it does |
|---|---|
| `DeviceHub-<version>-setup.exe` | installer: lets you choose the folder, needs no administrator rights, keeps the settings in `%APPDATA%\DeviceHub` |
| `DeviceHub-<version>-portable.zip` | portable: unpack it anywhere you can write and start `device-hub.exe`; the settings are in the `data` folder next to it |

You need Windows 11 x64 and WebView2, which Windows 11 already includes. The files are not signed, so Windows may warn you on the first start: More info, Run anyway. `SHA256SUMS.txt` next to them lets you check the download.

The two copies keep separate settings and do not run at the same time: starting the second one opens the window of the first.

To update, press "Check for updates" in the settings, then "Update": the program downloads the new version, checks its signature, waits for any write to a device to finish and opens again as the new version. This works for the installed program from version 0.3.0 on. You can always install the new version over the old one by hand. For the portable one, quit the program and replace everything except the `data` folder.

To remove an installed program, use Windows settings, Installed apps. Your settings stay unless you tick deleting the application data. For the portable one, turn off starting with Windows in its settings if you turned it on, quit it from the tray menu and delete its folder.

## Usage

1. Close the programs that control the same devices: Razer Synapse, AULA Toolkit and others. If Device Hub notices one, it warns you but does not close it.
2. Start `device-hub.exe`. A window opens, a block appears on the taskbar and an icon in the tray.
3. Click the block for the popup, right-click it for the menu. The block can be dragged.
4. Closing the window does not quit the program. Quit from the menu of the block or the icon.

The keyboard can be changed over the cable and over the dongle. Connect it with the cable the first time: other keyboards use the same dongle, so until then the program does not talk to it over the dongle. Over Bluetooth the mouse and keyboard do not accept settings, only the battery level is shown.

Mouse, earbuds and keyboard settings are kept in the devices themselves and work without the program. The block, notifications, hotkeys, wheel actions, mouse button macros and launching, live lighting and connecting the earbuds need the program running. The program's own settings are in `%APPDATA%\DeviceHub`, or in the `data` folder of the portable version.

### How the devices are protected

- The program asks for consent before the first write of each kind.
- Before the first write it saves the original values the device is able to report.
- After a write the value is read back where possible. What the device has not confirmed is not treated as applied.
- The program never touches firmware.

## Try it without devices

With simulation the program never talks to real devices and keeps separate settings:

```powershell
$env:HUB_SIM = 'mouse,keyboard,buds'
```

```powershell
./target/release/device-hub.exe
```

Add `huntsman` and `k235` to the list to see those keyboards too. The state of each device can be changed at the bottom of the Settings page. It can also be set at once, for example `mouse:asleep,buds:low`: `ready`, `low`, `asleep`, `absent`, `busy`, `refusing`, `bluetooth`. To return to real devices:

```powershell
Remove-Item Env:HUB_SIM
```

## Building from source

You need:
- Rust via [rustup](https://rustup.rs), the version is set in `rust-toolchain.toml`
- Build Tools for Visual Studio 2022 with the MSVC x64/x86 and Windows 11 SDK components
- Node.js 22 and npm

```powershell
npm install
```

```powershell
npm run tauri build
```

The program is `target/release/device-hub.exe`, the installer is in `target/release/bundle/nsis`. The first build downloads NSIS into `target`; add `-- --no-bundle` to skip the installer. Both release files are built by `uv run --no-project --python 3.12 scripts/release.py` into `target/dist`. For development, with the interface updating on the fly:

```powershell
npm run tauri dev
```

Checks:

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

Diagnostics in the terminal. Both commands only read, and `probe` also prints the exchange log:

```powershell
cargo run -p hub-cli -- status --lang en
```

```powershell
cargo run -p hub-cli -- probe --lang en
```

The log may contain the mouse's serial number. Remove it before showing the log to anyone.

| Path | Contents |
|---|---|
| `crates` | shared core, mouse, earbuds and keyboard protocols, diagnostics |
| `app` | window, tray, taskbar block |
| `ui` | interface |
| `models`, `themes`, `layouts`, `locales` | device models, themes, button layouts, texts: data only |
| `vendor` | borrowed code and sources used for reference |

## Limitations

- Windows 11 x64 only, and only the devices in the table.
- The block works on the main monitor with a horizontal taskbar. On the Smooth taskbar it chooses its place itself, cannot be dragged, moves a moment after the neighbouring islands and hides when there is no room. Checked with Smooth 0.7.1 only.
- Assignments, colours and the effect are read from the keyboard over the cable only. If the lighting is switched on the keyboard itself, the program cannot tell which mode it is, only that it differs, when it can notice that. A key with a macro in a mode the program does not enable is shown as "Other action" and stays as it was.
- Windows does not tell which keyboard a volume key came from, so wheel actions apply to other keyboards too while the S75 Pro is connected. F10 acts like a wheel press.
- The effect preview is approximate.
- Over the dongle the keyboard only confirms that it received the data. The data cannot be read back.
- The side lighting can only be turned on and off: its colour is changed on the keyboard with Fn + /, its mode with Fn + right Shift. The keyboard does not report whether it is on. The strip next to Home/End cannot be controlled from a computer, only with Fn + Z.
- The program does not check for updates by itself, only when you press the button. The portable version cannot replace itself, it only opens the release page.
- Keyboard macros play a set number of times. The "toggle" and "while held" modes are not enabled: the sources describe them differently.
- The keyboard blocks Win and Alt + Tab only together.
- The time on the keyboard screen is set only with a button, not on connection.
- Mouse button macros and program launching work only while the program is running: the mouse sends F13-F24 and the program does the rest.
- Before writing to the keyboard memory, live lighting pauses for about 5 seconds so that the write does not damage the data.

## Credits

Protocols and parts of the code come from open projects:
- [OpenRazer](https://github.com/openrazer/openrazer), [open-rzr](https://github.com/aspidovss/open-rzr), [freenapse](https://github.com/MatthewSaintBull/freenapse), [openrazer-win](https://github.com/Ar4ikov/openrazer-win) - mouse
- [QuickBuds](https://github.com/spizganed/QuickBuds), [EncoDeck](https://github.com/TIANLI0/EncoDeck) - earbuds
- [AULA Toolkit](https://github.com/livvaa/AulaToolkit), [aula-s75-pro-web-driver](https://github.com/tahmidxp96/aula-s75-pro-web-driver), [Aula_S75_Pro](https://github.com/osmanyalaz/Aula_S75_Pro) - AULA keyboard
- [OpenRazer](https://github.com/openrazer/openrazer), [openrazer-win](https://github.com/Ar4ikov/openrazer-win) - Huntsman Mini
- [Solaar](https://github.com/pwr-Solaar/Solaar) - Logitech
- the [Onest](https://github.com/googlefonts/onest) typeface

What exactly and under which licence: [THIRD_PARTY.md](THIRD_PARTY.md).

## Licence

[GPL-3.0](LICENSE). This is an unofficial project, not affiliated with or endorsed by Razer, OPPO, AULA or Logitech. The names belong to their owners and are used only to describe compatibility. The program comes with no warranty.
