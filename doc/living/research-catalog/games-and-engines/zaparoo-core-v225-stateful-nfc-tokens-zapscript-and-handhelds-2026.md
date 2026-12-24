---
title: "Zaparoo Core v2.10–v2.25.0 (Dec 2026): Stateful NFC Tokens, ZapScript, 9 Handheld OSes & Local JSON-RPC"
lane: "games-and-engines"
batch: "lane1-b064"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
tags:
  - "zaparoo"
  - "nfc"
  - "zapscript"
  - "mister-fpga"
  - "arcade-launcher"
  - "handhelds"
---

# Zaparoo Core `v2.10`–`v2.25.0` (Dec 2026): Stateful NFC Tokens, ZapScript, 9 Handheld OSes & Local JSON-RPC

## Executive Summary

**Zaparoo Core** (`ZaparooProject/zaparoo-core`) matured across 2026 from a MiSTer NFC launcher into a cross-platform physical-media and local-API arcade orchestrator, reaching **`v2.25.0` on December 7, 2026** ([Zaparoo Downloads](https://zaparoo.org/downloads/), [Zaparoo Core Releases](https://github.com/ZaparooProject/zaparoo-core/releases)). The headline `v2.25.0` feature gives physical NFC cards **writable on-token memory** (using a write-capable reader such as **PN532**), enabling cards that track play counts, work once per day, or carry **10 arcade credits** and spend one per scan—alongside a new **macOS menu-bar beta** (Apple Silicon & Intel) and metadata scrapers for **ScreenScraper, LaunchBox, and RetroAchievements** ([Zaparoo Core Releases](https://github.com/ZaparooProject/zaparoo-core/releases)).

Paired with `v2.23.0` (experimental builds for **nine retro handheld OSes** plus **Plex, Jellyfin, and RomM** linking) and `v2.16.0` (multi-user device profiles, portable offline ZIP backups, physical-disc matching, and native SteamOS emulators), Zaparoo provides a concrete blueprint for physical-token game launching across both FPGA cabinets ([MiSTer FPGA vs. Software Emulation](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md), [SuperStation One & MiSTer Pi](./superstation-one-and-mister-pi-2026-cyclone-v-fpga-hardware-cost-curve-and-dual-output-arcade-2026.md)) and native ROC Arcade shells (`#28437`).

## 2026 Zaparoo Core Release Evolution (`v2.10.0` -> `v2.25.0`)

| Release (2026)            | Key Additions & Architectural Shifts                                                                                                                                          | Impact on Cabinets & Handhelds                                                  |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| **`v2.10.0` (Mar 29)**    | ~25% faster media indexing + in-memory search cache; `**control:toggle_pause`, `**screenshot`, `**mister.wallpaper`; `ignore on connect`; PN532 port caching; >255 B NDEF fix | Eliminates slow library searches and accidental card-left-on-reader launches    |
| **`v2.16.0` (Jul 29)**    | **Device profiles** (per-user MiSTer saves & RetroAchievements); **portable ZIP backups**; **physical-disc launching**; native SteamOS emulators without EmuDeck/RetroDECK    | Enables shared family cabinets with isolated save states and zero cloud lock-in |
| **`v2.19`–`v2.21` (Oct)** | Libretro thumbnail scraping; MiSTer `Scripts` system; host status/power Device API; auto-advancing & timer-driven **playlists**                                               | Turns Zaparoo into a full attract-mode / kiosk and media-deck controller        |
| **`v2.23.0` (Nov 19)**    | Experimental builds for **9 handheld/retro OSes** (Knulli, ROCKNIX, AmberELEC, ArkOS, muOS, Lakka, RetroPie, Recalbox, Armada) + **Plex/Jellyfin/RomM**                       | Extends one token/ZapScript format across FPGA, PC, and ARM handhelds           |
| **`v2.25.0` (Dec 7)**     | **Stateful writable NFC tokens** (play counters, daily limits, credit-spending cards via PN532); **macOS beta**; ScreenScraper/LaunchBox/RA scrapers                          | Unlocks true coin-op/arcade-card economics and stateful physical cartridges     |

Sources: [Zaparoo Core Releases](https://github.com/ZaparooProject/zaparoo-core/releases), [Zaparoo Core v2.16.0](https://zaparoo.org/blog/core-v2.16.0/), [Zaparoo Core v2.10.0](https://zaparoo.org/blog/core-v2.10.0/), [Zaparoo Core Docs](https://zaparoo.org/docs/core/).

## Technical Deep Dive

### 1. Local Daemon, JSON-RPC Core API & Reader Abstraction

Zaparoo Core runs as a local service configured via `config.toml` and exposes a **local JSON-RPC Core API** plus an embedded Web UI at `http://<device-ip>:7497/app/` ([Zaparoo Core Docs](https://zaparoo.org/docs/core/)). Rather than hardcoding NFC hardware, Core abstracts **NFC readers, barcode/QR scanners, optical drives, MQTT topics, and file readers** into a unified token stream that evaluates **ZapScript** commands (`**control`, `**launch.random`, `**screenshot`, playlists) against a rebuildable local media database.

### 2. Stateful Tokens (`v2.25.0`) & Offline Reliability

Writing mutable state back to an NFC tag on scan (`v2.25.0`) requires a write-capable reader (such as a PN532 module) rather than a read-only USB HID reader ([Zaparoo Core Releases](https://github.com/ZaparooProject/zaparoo-core/releases)). On the reliability front, `v2.16.0` made local MiSTer backups plain offline ZIP archives (including Zaparoo config, MiSTer settings, input mappings, and per-profile saves) while keeping Warp cloud backup optional (\$3.99/month) ([Zaparoo Core v2.16.0](https://zaparoo.org/blog/core-v2.16.0/), [Zaparoo Core v2.10.0](https://zaparoo.org/blog/core-v2.10.0/)).

### 3. Caveats & Integration Friction

- **Optical Auto-Run Collisions (`v2.24.0`)**: MiSTer Main's built-in "Auto-run discs" must be disabled when using Zaparoo's reworked optical drive reader to avoid double launches ([Zaparoo Core Releases](https://github.com/ZaparooProject/zaparoo-core/releases)).
- **Database Rebuilds**: Major schema updates (`v2.21.0`, `v2.23.0`) require rebuilding the local media database, though favorites, history, mappings, and launcher overrides are preserved separately ([Zaparoo Core Docs](https://zaparoo.org/docs/core/)).

## Relevance to ROC Arcade (`#28437`)

- **Custom Launcher Target**: Because Zaparoo Core exposes a local JSON-RPC API (`:7497`), custom launchers, and ZapScript mappings across Linux, macOS, Windows, MiSTer, and 9 handheld OSes, ROC Arcade can register as a native Zaparoo custom launcher without building its own NFC/reader stack; see [Zaparoo Core Custom Launcher & Stateful Credit-Card Spec for ROC Arcade (Starter)](./zaparoo-core-custom-launcher-and-credit-tokens-for-roc-arcade-starter.md).
- **Arcade Credits & Attract Playlists**: `v2.25.0` writable credit tokens and `v2.21.0` timer-driven playlists map directly onto physical ROC Arcade demo cabinets.

## References

- [ZaparooProject/zaparoo-core Releases — GitHub](https://github.com/ZaparooProject/zaparoo-core/releases)
- [Zaparoo Core Documentation](https://zaparoo.org/docs/core/)
- [Zaparoo Downloads](https://zaparoo.org/downloads/)
- [Zaparoo Core v2.16.0 Release Post](https://zaparoo.org/blog/core-v2.16.0/)
- [Zaparoo Core v2.10.0 Release Post](https://zaparoo.org/blog/core-v2.10.0/)
