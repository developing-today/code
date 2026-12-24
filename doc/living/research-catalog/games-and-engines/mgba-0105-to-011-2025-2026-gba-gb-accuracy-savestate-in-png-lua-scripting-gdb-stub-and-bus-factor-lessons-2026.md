# mGBA (`0.10.5` -> `0.11`, 2025–2026): GBA/GB/GBC Accuracy, Savestate-in-PNG, Lua Scripting, GDB Remote Stub & Single-Maintainer Lessons

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`, `lane1-b046`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary Sources**:
  - [mGBA Official Site & `0.10.5` Release Announcement (Mar 8, 2025)](https://mgba.io/)
  - [mgba-emu/mgba GitHub Releases (`0.10.5`)](https://github.com/mgba-emu/mgba/releases)
  - [mgba-emu/mgba `README.md` (Architecture, Dependencies & Planned `0.11` Features)](https://github.com/mgba-emu/mgba/blob/master/README.md)

## Executive Summary

**mGBA** (MPL-2.0, C, created by Vicki Pfau in 2013) remains the reference cross-platform Game Boy Advance, Game Boy, and Game Boy Color emulator—combining high hardware accuracy, low-end full-speed execution, zero mandatory dependencies, and first-class developer tooling (Lua scripting, GDB remote debugging compatible with Ghidra/IDA Pro, ELF loading, and savestate-in-PNG snapshots). Its latest stable release, **`0.10.5` (Mar 8, 2025; Switch archive refreshed Nov 18, 2025)**, patched a subtle savestate-loading ROM corruption bug affecting titles like _Golden Sun_, resolved Wii large-ZIP crashes and updater regressions, and closed the `0.10.x` maintenance branch ahead of **`0.11`**.

## Architecture & Developer-First Core Design

1. **Zero Hard Dependencies**: mGBA's core library compiles without external libraries; every platform or power-user feature degrades cleanly when optional dependencies are omitted—Qt 5 (heavy GUI), SDL 2 (lightweight frontend + gamepad), `libpng`/`zlib` (screenshots and **savestate-in-PNG** embedding), `libelf` (direct homebrew ELF loading), `lua` + `json-c` (scripting + persistent storage API), `libedit` (CLI debugger), `ffmpeg` (video/GIF/WebP/APNG capture), and `SQLite3` (game databases).
2. **Debugging & Hardware-Peripheral Fidelity**: Unlike many consumer-only emulators, mGBA treats homebrew/reverse-engineering workflows as first-class: built-in BIOS fallback, IPS/UPS/BPS patching, local same-machine link cable, RTC, solar sensor (_Boktai_), motion/rumble, e-Reader, Game Boy Camera/Printer, configurable rewind, and a **GDB remote stub** that attaches directly to Ghidra or IDA Pro.
3. **Portability Footprint**: Ships native builds across Windows, macOS, Linux (x64 & arm64 AppImages ~23–24 MB), FreeBSD, Libretro/RetroArch, OpenEmu, Nintendo 3DS (1.16 MB), Switch (2.11 MB), Wii, and PS Vita.

## Failure Modes & Maintenance Trade-Offs

- **Savestate Desync/Corruption Surface (`0.10.5`)**: Even mature C emulators suffer subtle state-serialization bugs—`0.10.5` specifically fixed a bug where loading a savestate corrupted a small region of ROM memory until hard reset (_Golden Sun_).
- **Bus Factor of One**: The mGBA maintainer candidly documents that mGBA is written primarily by a single developer, leading to multi-year gaps between major releases (`0.10.0` in Oct 2022 -> `0.11` still in development across 2025–2026, with planned networked link cable, Dolphin/JOY bus link, MP2k high-quality audio mixing, TAS re-recording, and wireless adapter support).

## Relevance to `developing-today/code` & ROC Arcade (`#28437`)

mGBA's **savestate-in-PNG** format, zero-hard-dependency C core architecture, and **Lua + `json-c` scripting / GDB stub** model are directly transferable to ROC Arcade's cartridge host: embedding serialized game state inside a visual PNG thumbnail and exposing a deterministic scripting/debug hook enables automated regression testing and instant replay sharing.

## Related Research

- Starter synthesis: [mGBA Savestate-in-PNG & Lua/GDB Harness for ROC Arcade Cartridge Testing](./mgba-savestate-in-png-and-lua-gdb-harness-for-roc-arcade-cartridge-testing-2026.md)
- Multi-system & handheld comparisons: [Mesen2 -> `MesenCE` (`2.1.0`–`2.2.1`)](./mesen2-to-mesence-210-to-221-2025-2026-community-fork-cycle-accurate-multi-system-debugger-and-gb-link-cable-2026.md), [PPSSPP (`1.19`–`2.0.2`)](./ppsspp-119-to-202-2025-2026-xmb-lle-ir-jit-sdl3-metal-oboe-android-17-and-ad-hoc-relay-2026.md), and [Libretro & RetroArch Core ABI](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md)
