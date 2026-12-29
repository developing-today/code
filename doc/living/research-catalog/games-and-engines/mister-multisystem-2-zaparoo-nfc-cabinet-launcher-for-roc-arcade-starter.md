---
title: "MiSTer Multisystem² & Zaparoo NFC Cabinet Launcher for ROC Arcade"
lane: "games-and-engines"
batch: "lane1-b063"
status: "r2"
date: "2026-12-29"
refs:
  - "#20785"
  - "#28437"
tags:
  - "r2"
  - "mister-fpga"
  - "zaparoo"
  - "nfc"
  - "roc-arcade"
---

# MiSTer Multisystem² & Zaparoo NFC Cabinet Launcher for ROC Arcade

> **Status**: `r2` research article promoted from the `r1` starter draft seeded by [MiSTer Multisystem² (Analogue & Digital), SNAC Cartridges & Zaparoo NFC FPGA Consoles (2026)](./mister-multisystem-2-snac-cartridges-and-zaparoo-nfc-fpga-arcade-2026.md) and paired with [MiSTer FPGA vs. Software Emulation Latency](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md).

## Executive Summary

Delivering tactile, zero-menu "tap-a-cartridge-and-play" launching for the 298-game **ROC Arcade Catalog** (`#28437`) does **not** require inventing a proprietary NFC format. **Zaparoo Core** (Go, `GPL-3.0`) already runs on MiSTer FPGA, Linux (`systemd`), Windows, SteamOS, and Batocera, exposes a local **JSON-RPC Core API** and embedded Web UI (`http://<device-ip>:7497/app/`), and ships **ZapScript**—a compact tag-storage scripting language that supports **platform-conditional chaining** (`?when=[[platform == "mister"]]||...?when=[[platform != "mister"]]`) plus URL-backed **Zap Links** ([Zaparoo Core](https://zaparoo.org/docs/core/), [ZapScript](https://zaparoo.org/docs/zapscript/)). On the hardware side, Heber's **MiSTer Multisystem²** lineup (`Digital`, `Analogue`, and JAMMA `Arcade`) demonstrates how a fanless single-board Cyclone V FPGA console with an enclosure-mounted Zaparoo NFC reader, keyed SNAC cartridge slots, and CTRLDock low-latency I/O sets the ergonomics bar for dedicated living-room and cabinet builds ([MiSTer Multisystem²](https://multisystem.uk/products/mister-multisystem-2/), [Multisystem² Arcade](https://multisystem.uk/products/multisystem-2-arcade/)).

## Evidence Classification

### Verified Facts (Primary Sources)

- **MiSTer Multisystem² Hardware Family (Heber Ltd, UK)**: All three models use a custom 10-layer PCB with an integrated **Altera Cyclone V FPGA** (no DE10-Nano add-on required), **128 MB Alliance SDRAM** (single-bank—Heber explicitly omits dual-RAM to preserve simultaneous analogue + HDMI I/O), **1 GB ISSI LPDDR**, passive fanless heatsink cooling, over-voltage/over-current/thermal trip protection, internal I2C headers (e.g., TTY2OLED), and Zaparoo NFC reader support ([MiSTer Multisystem²](https://multisystem.uk/products/mister-multisystem-2/), [Heber Analogue](https://shop.heber.co.uk/mister-multisystem2-fpga-analogue-console-system-black-enclosure/)).
  - **Digital** (£228 inc. VAT / £190 ex. VAT): HDMI digital video (with Direct Video DAC support), 7-port powered USB 2.0 hub, enclosure-cover 2-screw Zaparoo NFC reader mount; **no** analogue video or SNAC cartridge slot ([Heber Digital](https://shop.heber.co.uk/mister-multisystem2-fpga-digital-console-system-black-enclosure/)).
  - **Analogue** (£276 inc. VAT / £230 ex. VAT): Adds 24-bit analogue video (DIP-switchable to 18-bit), 9-pin mini-DIN RGB + audio + C-Sync for SCART (Genesis 2/Mega Drive 2 cable), 15-pin VGA, 3.5mm audio + TOSlink S/PDIF, Ethernet, LTC RTC header, **SNAC cartridge slot** (SNES, NES, PlayStation, Saturn, N64, PC Engine, MT32Pi, S-Video), and 50-way expansion ([MiSTer Multisystem²](https://multisystem.uk/products/mister-multisystem-2/), [Heber Analogue](https://shop.heber.co.uk/mister-multisystem2-fpga-analogue-console-system-black-enclosure/)).
  - **Arcade (JAMMA)** (£270 inc. VAT / £225 ex. VAT): Adds 56-way hard-gold JAMMA edge fingers, hardware C-Sync + 15-pin VGA, onboard **CTRLDock Arcade** (up to 9 action buttons/player, dual trackball/spinner/optical headers, CPS1/2 kick harness), 10W Class-D amp with physical volume knob, 4 external USB 2.0 ports, slide-rail cabinet mounts, and CC-BY-SA 3D-printable enclosure files ([Multisystem² Arcade](https://multisystem.uk/products/multisystem-2-arcade/), [Heber Arcade](https://shop.heber.co.uk/multisystem2-arcade-system-jamma-with-black-enclosure/)).
- **Zaparoo Core & Companion Ecosystem**: `zaparoo-core` (Go, **GPL-3.0**) manages USB NFC readers (e.g., PN532 via Apache-2.0 `go-pn532`), barcode/QR scanners, optical drives, MQTT, and custom launchers across MiSTer, Linux (`systemd` user service), Windows, SteamOS, and Batocera; companion tools include `go-zapscript` (`Apache-2.0`), `go-slugs` (`Apache-2.0`), `zaparoo-app` (`Apache-2.0`, iOS/Android/Web), `zaparoo-frontend` (Rust), and `zaparoo-esp32` (wireless ESP32 NFC reader with haptic/audio feedback) ([Zaparoo Core](https://zaparoo.org/docs/core/), [`ZaparooProject` GitHub](https://github.com/ZaparooProject)).
- **ZapScript Syntax & Dual-Target Capability (Answers Design Question #1)**: ZapScript fits compactly on NFC tags and supports `||` command chaining, `?key=value` parameters, `?when=[[platform == "..."]]` conditional branching, `launch` / `launch.title` / `launch.random`, `input.coinp1`–`input.coinp4`, `mister.core` / `mister.mgl`, `http.get` / `http.post`, `execute`, and **Zap Links** (URL-backed tokens that launch/download on a Zaparoo device and open the game web page when tapped on a phone) ([ZapScript](https://zaparoo.org/docs/zapscript/), [Zaparoo Integrate](https://zaparoo.com/integrate/)).

### Vendor Claims

- Heber describes Multisystem²'s FPGA hardware synthesis + direct RGB SCART / SNAC / CTRLDock path as cycle-accurate and lag-free, enabling real CRT light-guns that software emulation cannot match ([MiSTer Multisystem²](https://multisystem.uk/products/mister-multisystem-2/)).
- Zaparoo positions `zaparoo-core` as free to ship on hardware/software under GPLv3 with zero license fee and notes Zap Link URLs allow updating target game links without reprinting physical NFC cards ([Zaparoo Integrate](https://zaparoo.com/integrate/)).

### Speculation & Unverified Local Assumptions

- End-to-end **tap-to-first-frame launch latency** from an NTAG215 scan through `zaparoo-core` (PN532 USB or `zaparoo-esp32`) into a native **ROC Arcade** Linux `x86_64` / `arm64-linux` host has **not** yet been measured locally.
- Exact USB polling + compositor frame latency delta between a software ROC Arcade Linux host (1000 Hz USB HID + Wayland/KMS DRM) and Multisystem²'s SNAC / CTRLDock hardware path remains to be benchmarked in our lab ([MiSTer FPGA vs. Software Emulation Latency](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)).

## Dual-Platform NFC Token Schema & Hardware Decision Matrix

### 1. Zaparoo-Compatible Dual-Launch Tag Payload (NTAG215, 504 Bytes Usable)

A single physical NFC card can launch a MiSTer FPGA core on a Multisystem² cabinet **and** launch the corresponding ROC Arcade cartridge on a Linux/Windows/SteamOS host without re-flashing:

```text
@Arcade/Defender?when=[[platform == "mister"]]||@RocArcade/defender?when=[[platform != "mister"]]
```

Alternatively, for web-playable or distributable cards, write a **Zap Link** URL pointing to a `Launchpad` cartridge manifest route: phones open the browser-playable game page directly, while `zaparoo-core` resolves the ZapScript payload and launches the local ROC Arcade host via a custom `config.toml` launcher (or local JSON-RPC bridge on port `7497`).

### 2. Cabinet Hardware Trade-Off Matrix (Answers Design Questions #2 & #3)

| Platform Option                                          | Video & CRT Output                                  | Input Latency Path                                                     | NFC / Physical Media                       | Best Fit for ROC Arcade                                                   |
| -------------------------------------------------------- | --------------------------------------------------- | ---------------------------------------------------------------------- | ------------------------------------------ | ------------------------------------------------------------------------- |
| **Multisystem² Digital** (£228 inc. VAT)                 | HDMI + Direct Video DAC only                        | 7-port USB 2.0 + CTRLDock (no SNAC slot)                               | Built-in enclosure-cover Zaparoo NFC mount | Modern HDMI living-room MiSTer box (no CRT)                               |
| **Multisystem² Analogue** (£276 inc. VAT)                | 24-bit RGB SCART + 15-pin VGA + HDMI + TOSlink      | Keyed **SNAC cartridges** (light-guns, native console pads) + CTRLDock | Built-in enclosure-cover Zaparoo NFC mount | Fanless living-room CRT + HDMI FPGA reference rig                         |
| **Multisystem² Arcade** (£270 inc. VAT)                  | 24-bit JAMMA C-Sync + 15-pin VGA (no built-in HDMI) | Onboard **CTRLDock Arcade** (9 btn/P, trackball/spinner, kick harness) | USB Zaparoo NFC reader                     | Dedicated JAMMA arcade cabinet running MiSTer cores                       |
| **Linux `x86_64` / `arm64-linux` Host + `zaparoo-core`** | HDMI / DisplayPort / KMS DRM                        | 1000 Hz USB HID / arcade encoder (software frame pipeline)             | USB PN532 or wireless `zaparoo-esp32`      | **Primary ROC Arcade native cabinet host** (runs pure Roc games directly) |

## Prototype & Verification Plan (Answering Next Steps)

1. **Custom Zaparoo Launcher Bridge**: Register a `RocArcade` custom launcher in `zaparoo-core`'s `config.toml` mapping `@RocArcade/<slug>` (matching `doc/roc-arcade-program/games/<slug>.md`) to `roc-arcade-host --cartridge <slug>`, keeping `zaparoo-core` (GPL-3.0) strictly out-of-process over subprocess exec or local JSON-RPC (`:7497`) so no GPL-3.0 code links into MIT/Apache `developing-today/code` binaries.
2. **Tap-to-First-Frame Latency Harness**: Timestamp PN532 NTAG215 detection -> `zaparoo-core` JSON-RPC event -> ROC Arcade host process start -> first presented frame on Linux `x86_64` and `arm64-linux` (target `< 500 ms` warm / `< 1.5 s` cold).
3. **Input Latency Baseline**: Compare 1000 Hz USB arcade encoder + KMS/DRM ROC Arcade host against Multisystem² SNAC / CTRLDock using a high-speed camera LED-to-pixel test.

## Concrete Relevance to `developing-today/code`

- **Roc (ROC Arcade Catalog `#28437`)**: Adopt ZapScript `@RocArcade/<slug>` tokens and Zap Links as the canonical physical-cartridge launch convention so every game in the 298-game catalog can be printed as an NTAG215 card that launches locally on Linux/Windows/SteamOS cabinets and degrades to a browser play link on phones.
- **Launchpad**: Host **Zap Link** resolver endpoints on `Launchpad` (`/arcade/<slug>`) so tapping a physical ROC Arcade NFC card on a phone opens the Wasm/web build directly while a cabinet running `zaparoo-core` resolves the same URL to a local cartridge launch without reprinting cards.
- **`id`**: Store user NFC card mappings, play history, and physical collection decks as local-first `id` records synced over Iroh, avoiding vendor lock-in to cloud-only token services.
- **Super**: Super's kiosk/cabinet fleet manager can provision `zaparoo-core` `config.toml` launcher tables and monitor real-time scan/launch health over Zaparoo's local JSON-RPC API (`:7497`) or MQTT hooks.
- **Fleet**: Keep `zaparoo-core` (`GPL-3.0`) isolated as an OS-level systemd service package in Nix/Linux kiosk images while keeping `id`/`Roc` binaries cleanly separated across the JSON-RPC / CLI boundary.

## Primary Sources

- [MiSTer Multisystem² Product Page](https://multisystem.uk/products/mister-multisystem-2/)
- [MiSTer Multisystem² Arcade (JAMMA) Product Page](https://multisystem.uk/products/multisystem-2-arcade/)
- [Heber Shop: MiSTer Multisystem² Digital](https://shop.heber.co.uk/mister-multisystem2-fpga-digital-console-system-black-enclosure/)
- [Heber Shop: MiSTer Multisystem² Analogue](https://shop.heber.co.uk/mister-multisystem2-fpga-analogue-console-system-black-enclosure/)
- [Heber Shop: MiSTer Multisystem² Arcade (JAMMA)](https://shop.heber.co.uk/multisystem2-arcade-system-jamma-with-black-enclosure/)
- [Zaparoo Documentation](https://zaparoo.org/docs/)
- [Zaparoo Core Reference](https://zaparoo.org/docs/core/)
- [ZapScript Language Reference](https://zaparoo.org/docs/zapscript/)
- [Zaparoo Hardware & Software Integration](https://zaparoo.com/integrate/)
- [`ZaparooProject` GitHub Organization](https://github.com/ZaparooProject)
