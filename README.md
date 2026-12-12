<h1 align="center">cleanshark</h1>

<p align="center">A tiny, unofficial Razer Synapse alternative for the BlackShark V2 HyperSpeed: battery in the tray, onboard EQ, mic volume, and nothing else running.</p>

<p align="center">
  <a href="https://github.com/Spectator15/cleanshark/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Spectator15/cleanshark?label=release"></a>
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20%7C%20Linux-blue">
  <img alt="Headset" src="https://img.shields.io/badge/headset-BlackShark%20V2%20HyperSpeed-44D62C">
  <img alt="Firmware tested" src="https://img.shields.io/badge/firmware%20tested-v1.7.0.0-lightgrey">
  <img alt="Licence" src="https://img.shields.io/badge/licence-MIT-lightgrey">
</p>

<p align="center"><img alt="cleanshark settings window" src="docs/window.png" width="420"></p>

## Quick start

> [!WARNING]
> Only the **Razer BlackShark V2 HyperSpeed** is supported (2.4 GHz receiver `1532:0565`, or USB-C cable `1532:056E`). The BlackShark V2, V2 X, V2 Pro and V3 use different hardware and will not be detected.

[Download cleanshark.exe](https://github.com/Spectator15/cleanshark/releases/latest/download/cleanshark.exe)

1. Quit Razer Synapse from the tray, then turn it off in **Task Manager → Startup apps**. Synapse fights cleanshark over the EQ (see [why](#why-this-exists)).
2. Put `cleanshark.exe` somewhere permanent, for example `%LOCALAPPDATA%\Programs\cleanshark`, and run it. It's unsigned, so Windows may show **Windows protected your PC**: choose **More info → Run anyway**.
3. Your battery level appears in the tray. New icons can hide behind the **^** arrow; drag it onto the taskbar.
4. **Left-click** the icon for the settings window, **right-click** for quick EQ presets. Tick **Start with Windows** in either.

To remove it, untick **Start with Windows**, choose **Quit**, and delete the exe. Your EQ stays on the headset.

### Linux

Build from source (Rust stable). The udev rule lets your desktop user talk to the headset without root:

```sh
sudo cp packaging/linux/70-cleanshark.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=hidraw
cargo build --release && ./target/release/cleanshark
```

The tray icon uses StatusNotifierItem (built into KDE Plasma; GNOME needs the AppIndicator extension). Tick **Start on login** in the tray menu or window.

## Why this exists

Synapse was using about **390 MB of RAM across 13 processes and 2 always-on services** on my PC, just to show a battery level and switch EQ presets. That annoyed me enough to build my own.

While building this I also found that Synapse doesn't use the headset's own EQ at all. It switches it off and runs your curve in software, and it writes the curve into the headset **5 dB too low** because it skips an offset the chip needs. When Synapse closes, the headset falls back to that broken curve, so everything sounds quieter.

cleanshark talks to the headset directly, stores your EQ on the headset properly, and gets out of the way.

## What it does

- Shows the battery level as a number in the tray, with a small headphone mark. White normally, green while charging, amber at 15% or less, grey when the headset is off
- Warns once per discharge when the battery drops to 15%
- Switches EQ presets (Custom, Game, Music, Movie, Flat) and follows the EQ button on the headset live
- Edits the 10-band Custom EQ, stored **on the headset**, so it works with no software running and on other devices too
- Copies and imports EQ curves as plain text, so you can share yours or try someone else's
- Imports EQ curves from Razer Synapse profile exports (`.synapse3`), so moving over from Synapse keeps your sound
- Protects your Custom EQ: if Synapse (or anything else) overwrites it, cleanshark puts it back
- Sets the Windows volume of the headset microphone
- Sets the sleep timer (any length, not just 15/30/45/60 minutes) and the receiver light
- Reconnects on its own when the receiver is replugged, the headset wakes up, or Explorer restarts
- Warns you when Synapse is running

| | Razer Synapse | cleanshark |
| --- | --- | --- |
| Always running | 13 processes + 2 services | 1 process |
| Memory | about 390 MB | about 5 MB (tray) |
| Settings window | part of the above | about 22 MB, only while open |
| Where your EQ runs | software, on the PC | on the headset |

## Sharing EQ curves

The **Custom** preset is yours to shape: drag the points in the window and it's saved on the headset. To share or try other curves:

- **Import** opens a curve file or a Synapse profile. You can also **drag either onto the window**.
- **Paste** imports a curve copied as text.
- **Copy** puts your Custom curve on the clipboard as one line of text, ready to paste into Discord, a forum, or a file.

A curve looks like this, and plain lists like `2 3 3 2 2 2 3 3 2 2` work too:

```text
cleanshark eq  31:+0 63:+1 125:+1 250:+0 500:+0 1k:+0 2k:+1 4k:+1 8k:+0 16k:+0
```

Values are dB. The headset takes whole numbers from -9 to +6, so decimals are rounded and anything beyond that range is limited, and cleanshark tells you which bands were changed. Importing only replaces the Custom slot; the factory presets are untouched, and **Revert** goes back to what you had when the window opened.

On this headset, boosting EQ bands above +1 dB makes it hiss or go static during playback (tested by A/B comparison). Keep Custom bands at +1 dB or lower and use the volume for loudness. cleanshark's window shows a quiet warning when a Custom band goes above +1 dB.

### Coming from Synapse

In Synapse, export your headset profile (**⋯ next to the profile → Export**), then **Import** the `.synapse3` file or drop it on the cleanshark window. Synapse keeps a curve for every mode, so cleanshark lists them all: the one you were using is marked **in use**, and each shows its values before you pick it.

Synapse allows -12 to +12 dB, so a band set beyond the headset's range is limited and flagged in amber. Only the curves are read from the profile; nothing else in it is used. `.synapse4` exports haven't been checked yet: if you have one with a headset EQ in it, opening an issue with it helps.

Curves people have shared live in [`eq/`](eq). Mine is [`eq/spectator15.txt`](eq/spectator15.txt): a warm, slightly forward everyday curve. Add yours with a pull request.

<details>
<summary><b>How it works</b></summary>

- The receiver exposes a vendor HID channel (usage page `0xFF14`, report ID 2, 64-byte frames with an XOR checksum). cleanshark opens only that channel, never the audio or media-key interfaces.
- Every setting is a GET/SET command pair. A change only counts once the headset acknowledges it **and** reading it back returns the new value.
- The EQ button sends its own event, so presets update instantly without constant polling. Battery is read every 30 seconds.
- Custom EQ writes follow the sequence the protocol needs: enable EQ, select Custom, write bands with the +5 wire offset, wait 40 ms, select Custom again. The documented "audio enhancement" command is never sent because firmware v1.7 rejects it.
- The tray is plain Win32 with no UI framework. The settings window is a separate process drawn on the CPU, so closing it frees all of its memory and it never loads the graphics driver (the AMD OpenGL driver alone cost about 80 MB).

The full command table and what was verified on hardware are in [docs/PROTOCOL.md](docs/PROTOCOL.md).

</details>

<details>
<summary><b>The Synapse EQ problem</b></summary>

- While Synapse runs, it turns the headset's EQ stage off and applies your curve in software.
- It writes the custom curve without the +5 offset the MediaTek chip expects, so a flat curve is stored as -5 dB on every band.
- When Synapse exits it turns the headset EQ back on, which leaves you playing that quieter curve.

cleanshark remembers your **Custom** curve (saved whenever you edit or import it in the window). When it starts, and a few seconds after Synapse exits, it checks the headset and rewrites the curve if it no longer matches, keeping whichever preset you had selected.

</details>

<details>
<summary><b>Testing status</b></summary>

Tested on one BlackShark V2 HyperSpeed with receiver and headset firmware **v1.7.0.0**, Windows 11 build 26200:

- Every read, and every write with readback: presets, custom EQ, EQ on/off, sleep timer, receiver light, Bluetooth do-not-disturb
- Backup and exact restore of all settings
- EQ button events, receiver unplug/replug, headset off/on, Explorer restart
- Low-battery alert (faked level), Synapse detection and warning, EQ repair after Synapse damage
- Mic volume against Windows Sound settings
- Curve Copy / Paste / Import, and importing a real Synapse 3 profile export with 8 curves

On Linux (CachyOS, KDE Plasma 6.8, Wayland): reads, presets, tray icon and menu, mic volume, file picker.

**Not tested yet:** the USB-C cable connection (`1532:056E`), other firmware versions, PC sleep/resume, `.synapse4` exports. The cable path follows the same documented protocol but has not run on real hardware here.

</details>

<details>
<summary><b>Limitations</b></summary>

- One headset model only. No Bluetooth control; settings go through the receiver or cable.
- No THX Spatial Audio, and none of Synapse's software mic effects (noise gate, vocal clarity, mic EQ). Those live in Synapse, not the headset.
- No headset volume control: the volume wheel works inside the headset. Windows volume works as normal.
- The headset EQ works in whole dB from -9 to +6 per band.
- Running Synapse at the same time means two apps changing the same settings. cleanshark warns you, but it can't stop Synapse.
- The exe is unsigned, so SmartScreen warns on first run.

</details>

<details>
<summary><b>File locations</b></summary>

| Path | What |
| --- | --- |
| Wherever you put `cleanshark.exe` | The app (tray and settings window) |
| `%APPDATA%\cleanshark\config.txt` | Your protected Custom curve |
| `%LOCALAPPDATA%\cleanshark\cleanshark.log` | Short log of connects and repairs (capped at 256 KB) |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` → `cleanshark` | Only while **Start with Windows** is ticked |
| Linux: `~/.config/cleanshark/config.txt`, `~/.local/state/cleanshark/cleanshark.log`, `~/.config/autostart/cleanshark.desktop` | Same three, in the XDG folders |

Headset settings are never cached on the PC; they're read from the headset.

</details>

## Development

Rust (stable): MSVC toolchain on Windows, or any Linux with `libudev`. The Windows SDK resource compiler is used to embed the icon and file details; builds without it still work, just without them.

| Location | Purpose |
| --- | --- |
| `src/protocol.rs` | Frames, checksum, validated settings, button events (pure code, unit tested) |
| `src/device.rs` | HID transport: one exchange at a time, reply matching, readback |
| `src/tray.rs`, `src/worker.rs` | Tray icon, menu, alerts, and the thread that owns the headset |
| `src/window.rs`, `src/link.rs`, `src/mic.rs` | Settings window, its headset thread, Windows mic volume |
| `src/bin/csdiag.rs` | Command-line diagnostic and test tool |
| `src/eqtext.rs` | EQ curve text format for Copy / Paste / Import (unit tested) |
| `src/synapse_import.rs` | Reads EQ curves from Synapse profile exports (unit tested with made-up profiles) |
| `src/filepicker.rs`, `src/clipboard.rs` | Windows Open dialog and clipboard |
| `src/*_linux.rs`, `packaging/linux/` | Linux versions of the tray, mic, clipboard, file picker and autostart; udev rule |
| `examples/` | Icon generator, tray icon previews, Windows volume dump, Synapse profile dump |
| `eq/` | Shared EQ curves |
| `docs/PROTOCOL.md` | Protocol notes and hardware verification record |

```powershell
cargo test
cargo build --release
cargo run --example make_icon      # after changing the icon design
```

`csdiag` reads and changes settings from the command line, and is how everything was verified. It's built alongside the app and also attached to each [release](https://github.com/Spectator15/cleanshark/releases/latest):

```powershell
csdiag read                  # every setting, read-only
csdiag listen 30             # passive: print every frame the headset sends
csdiag snapshot              # save all settings before experimenting
csdiag restore               # put the newest snapshot back exactly
csdiag eq 0 1 1 0 0 0 1 1 0 0
csdiag preset game
```

Set `CLEANSHARK_FAKE_BATTERY=14` before starting the tray to test the low-battery look and alert.

<details>
<summary><b>Research references and credits</b></summary>

The protocol was reimplemented from public documentation and cross-checked against these projects. No code was copied from them, and listing them doesn't imply endorsement.

| Project | What I looked at |
| --- | --- |
| [justik13/razer-blackshark-v2-hyperspeed-webhid](https://github.com/justik13/razer-blackshark-v2-hyperspeed-webhid) | The reverse-engineered MediaTek protocol for this exact headset (MIT, notice in [THIRD_PARTY.md](THIRD_PARTY.md)) |
| [openrazer PR #2974](https://github.com/openrazer/openrazer/pull/2974) | Independent hardware validation on fw v1.7, status codes, and the unsupported `0x9D` command |
| [openrazer issue #2316](https://github.com/openrazer/openrazer/issues/2316) | Device descriptors and USB captures of this headset |
| [HeyOkay/HaloBattery PR #437](https://github.com/HeyOkay/HaloBattery/pull/437) | Battery reader test vectors used to check frame building |
| [A1mAssist/OpenSynapse #27](https://github.com/A1mAssist/OpenSynapse/issues/27) | Confirmation of the report-ID-2 channel and domain bytes |
| [Viz78/URCA](https://github.com/Viz78/URCA) | The idea of a minimal Synapse replacement; it targets the V2 Pro, which uses a different protocol |
| [JohnsonRan/OpenSynapse](https://github.com/JohnsonRan/OpenSynapse) | Visual reference for the black-and-green layout |

Libraries and assets shipped inside the exe:

| Component | Licence |
| --- | --- |
| [egui](https://github.com/emilk/egui) and [egui_software_backend](https://github.com/DGriffin91/egui_software_backend) | MIT or Apache-2.0 |
| [winit](https://github.com/rust-windowing/winit) | Apache-2.0 |
| [hidapi](https://github.com/ruabmbua/hidapi-rs) | MIT |
| [zip](https://github.com/zip-rs/zip2) | MIT |
| [roxmltree](https://github.com/RazrFalcon/roxmltree) and [flate2](https://github.com/rust-lang/flate2-rs) | MIT or Apache-2.0 |
| [fontdue](https://github.com/mooman219/fontdue) | MIT, Apache-2.0 or Zlib |
| [windows-rs](https://github.com/microsoft/windows-rs) | MIT or Apache-2.0 |
| [Space Grotesk](https://github.com/floriankarsten/space-grotesk) font | SIL Open Font License 1.1 ([assets/fonts/OFL.txt](assets/fonts/OFL.txt)) |

**Code adaptation:** none. See [THIRD_PARTY.md](THIRD_PARTY.md) for retained notices.

</details>

## Disclaimer and licence

This is an unofficial personal tool. It isn't affiliated with or endorsed by Razer, and "Razer", "Synapse", "BlackShark" and "HyperSpeed" are Razer's trademarks, used here only to say which headset this works with. It only sends commands documented and verified on this headset, but it's provided as-is: use it at your own risk.

Released under the [MIT License](LICENSE).
