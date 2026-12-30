# Sonarion

**English** | [Français](README-fr.md)

[![Release](https://img.shields.io/github/v/release/StillUploading/sonarion?label=release&color=orange)](https://github.com/StillUploading/sonarion/releases)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Linux%20x86__64-lightgrey.svg)](#requirements)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)](https://www.rust-lang.org/)

A lightweight Linux desktop application to manage JBL headphones over Bluetooth Low Energy.
Sonarion replaces the core features of the mobile companion app with a native GUI and a single
executable — without interrupting audio playback.

![Sonarion](assets/screenshot.png)

> **Disclaimer:** Sonarion is an independent, unofficial project. It is not affiliated with,
> endorsed by, or sponsored by JBL or Harman International. "JBL" is a trademark of its respective
> owner and is used here only to describe interoperability. Sonarion ships no proprietary code,
> firmware, logos, or assets from the original application.

---

## Features

- **Device discovery and selection** — lists nearby JBL devices over BLE, with automatic handling of
  rotating LE addresses.
- **Battery & device information** — battery level, charging state, product ID, firmware version and
  Bluetooth addresses.
- **Volume Limit (Safe Sound)** — enable or disable the headphone volume limit.
- **Equalizer** — 7 presets for the JBL Tune 720BT: Off, Studio, Bass, Club, Extreme Bass, Vocal,
  Jazz.
- **Smart Audio / Video** — choose Normal, Audio or Video mode.
- **VoiceAware** — Off, Low, Medium or High.
- **Auto Power Off** — disable it or pick 15 / 30 / 60 / 120 / 180 / 240 minutes.
- **Voice Prompts** — switch between full voice prompts and tones only; displays the installed
  language pack.
- **Non-intrusive** — connects to the headphone control channel only. The classic Bluetooth audio
  connection (A2DP) continues undisturbed while you listen to music.

## Compatibility

Validated on the **JBL Tune 720BT** (firmware 2.9.0).

| Category | Details |
|---|---|
| **Fully supported** | JBL Tune 720BT |
| **May work partially** | Other JBL models using the same Harman U3 "`AA …`" command set over BLE GATT (e.g. some Tune / Live series headphones). UI presets and Smart modes are specific to the 720BT. |
| **Not supported** | Devices using Harman Protocol 4, SPP/RFCOMM control, classic Bluetooth only, Avnera/Realtek platforms, or advanced TWS features. |

The commanded features are listed in the table below; anything not supported by the headphone's
firmware is simply ignored by the device.

## Requirements

- Linux (tested on Debian) with X11 or Wayland
- BlueZ 5.x running, with D-Bus system bus access for the user
- A Bluetooth LE capable adapter
- A supported JBL headphone, powered on and within range

## Installation

### Option 1 — Prebuilt binary

Download the latest `sonarion-linux-x86_64` from the
[Releases](https://github.com/StillUploading/sonarion/releases) page:

```bash
chmod +x sonarion-linux-x86_64
./sonarion-linux-x86_64
```

### Option 2 — Build from source

```bash
git clone https://github.com/StillUploading/sonarion.git
cd sonarion
cargo build --release
./target/release/sonarion
```

Dependencies (downloaded automatically by Cargo): `eframe`/`egui` for the GUI, `zbus` for D-Bus and
BlueZ, and `tokio` as the async runtime. No system development packages are required beyond a
standard Rust toolchain and the runtime libraries already provided by BlueZ/X11.

### Desktop integration (optional)

```bash
install -Dm755 target/release/sonarion ~/.local/bin/sonarion
install -Dm644 assets/sonarion.png ~/.local/share/icons/hicolor/512x512/apps/sonarion.png
install -Dm644 sonarion.desktop ~/.local/share/applications/sonarion.desktop
```

## Usage

1. Launch `sonarion`.
2. Press **Scan for devices** if your headphone is not listed yet, then select it.
3. Press **Connect**. The status indicator turns green once the control channel is ready.
4. Adjust settings — changes are applied immediately and the UI reflects the headphone's state.

The headphone's BLE address can change after a power cycle; Sonarion scans again and lists it under
the new address automatically.

## How It Works

Sonarion talks to the headphone's BLE GATT control service directly through BlueZ over D-Bus. It
does **not** touch the classic Bluetooth audio profiles (A2DP/HFP), so music playback is not
interrupted when connecting, refreshing or closing the app.

```text
┌──────────────┐   D-Bus (BlueZ)   ┌──────────┐   BLE GATT    ┌────────────────┐
│  Sonarion    │ ◄───────────────► │  BlueZ   │ ◄───────────► │  JBL headphones│
│  (Rust GUI)  │                   │  (hci0)  │   AA protocol │  (control)     │
└──────────────┘                   └──────────┘               └────────────────┘
                                          │       classic Bluetooth (A2DP)
                                          └──────────────────────────► audio
```

### Protocol summary

The control protocol was reconstructed by analyzing the official Android application's behavior
(black-box protocol observation) and public device descriptions. Frames have the form
`AA <cmd> <len> <payload>` on the following GATT service:

- Service: `65786365-6c70-6f69-6e74-2e636f6d0000`
- Notifications (device → host): `…0001`
- Writes (host → device): `…0002`

| Feature | Command |
|---|---|
| Device info | request `AA 11 00`, notification `AA 12 …` |
| Battery | request `AA 25 01 00` |
| All status (ANC, auto-off, EQ preset) | request `AA 21 01 30`, notification `AA 22 …` |
| Volume Limit get / set | `AA A5 01 01` / `AA A5 03 00 01 <0\|1>` |
| Equalizer preset | `AA A2` (120-byte frame, little-endian length, Q ×10) |
| Smart Audio / Video get / set | `AA 82 00` / `AA 81 08 <aac> <sbc> <latency> <latency2>` |
| VoiceAware get / set | `AA 98 01 01` / `AA 98 03 00 <level> <on>` |
| Auto Power Off set | `AA 33 04 <on> <min_lo> <min_hi> 00` |
| Voice Prompts status / set | `AA 93 01 04` / `AA 93 02 03 <0\|1>` |
| Prompt language (read-only) | `AA 93 01 01` |

Notes:

- ANC / Ambient Aware are not exposed: the Tune 720BT has no ANC hardware and ignores `AA 31`,
  `AA 32` and `AA 91`. The protocol code can be extended for ANC-capable models.
- Reading custom EQ curves or left/right balance is not supported by the Tune 720BT firmware.
- Changing the voice prompt language requires an OTA language pack and is not implemented.

## Troubleshooting

| Problem | Solution |
|---|---|
| No devices listed | Make sure the headphone is on and in pairing/advertising mode; press **Scan for devices**. |
| `Bluetooth adapter not found` | Check `bluetoothctl show` and ensure the `bluetooth` service is running. |
| Permission denied on D-Bus | Ensure your user is allowed to use BlueZ (usually being in the `bluetooth` group is sufficient). |
| Device listed but connection fails | Move closer, toggle the headphone off/on, then scan and connect again. |
| UI shows old values | Press **Refresh state** to re-query the device. |

## Project Structure

```text
sonarion/
├── src/
│   ├── main.rs        # egui interface
│   ├── ble.rs         # BlueZ D-Bus: scan, LE connection, GATT, notifications
│   └── protocol.rs    # frame encoding/decoding and EQ presets
├── assets/            # icon and screenshot
├── Cargo.toml
├── Cargo.lock
├── sonarion.desktop
├── README.md
├── README-fr.md
└── LICENSE
```

## License

MIT — see [LICENSE](LICENSE).

---

[Français](README-fr.md)
