---
title: "BizHawk v2.10–v2.11.1 (2025–2026): Multi-System TAS Emulator, .bk2 Deterministic Replays, TAStudio, Waterbox Sandboxing, Lua 5.4 / C# External Tools, and Verification Patterns for ROC Arcade"
category: "games-and-engines"
lane: "research-library-lane1"
batch: "research-library-lane1-b091-v1"
status: "active"
last_verified: "2026-12-26"
refs:
  - "#20785"
  - "#28437"
---

# BizHawk `v2.10`–`v2.11.1` (2025–2026): Multi-System TAS Emulator, `.bk2` Deterministic Replays, TAStudio, Waterbox Sandboxing, Lua 5.4 / C# External Tools, and Verification Patterns for ROC Arcade

## Executive Summary

[BizHawk](https://github.com/tasemulators/bizhawk) (`EmuHawk` frontend + `DiscoHawk` disc converter, 23,799 commits, 121 contributors; C# `39.3%`, C++ `32.5%`, C `23.3%`, Lua `2%`, Rust `0.5%`) is the de facto multi-system emulator for Tool-Assisted Speedrunning (TAS), deterministic input recording (`.bk2` movies), frame-accurate savestate branching (**TAStudio**), and scripted hardware inspection across 30+ consoles, handhelds, arcade boards, and fantasy consoles (including `MAME`, `Ares64`, `BSNES`, `melonDS`, `Encore`/3DS, `DSDA-Doom`, `DOSBox-X`, `TIC-80`, and experimental `PPSSPP` in `2.11.1`) ([BizHawk Releases](https://github.com/TASEmulators/BizHawk/releases)).

For **ROC Arcade (`#28437`)**, BizHawk is valuable for two complementary reasons:

1. **Deterministic Verification & Replay UX Blueprint**: BizHawk demonstrates what a first-class deterministic game verification harness looks like—combining power-on deterministic `.bk2` input logs, subframe-capable stepping (`SubBSNESv115+`), named/branching savestates, memory-domain inspection, headless/CLI scripting (`--lua=...`), and structured external tools.
2. **Architectural Cautionary Tale on Retrofitting Determinism**: Because BizHawk hosts legacy C/C++ emulators that were never designed for pure functional state transitions, it relies on **Waterbox** (sandboxed native memory arenas), a Windows-first WinForms/Mono runtime restricted to **x86_64 Windows and Linux** (no macOS, Android, iOS, or WebAssembly), and manual SaveRAM flushing. ROC Arcade's pure-Roc state-transition model and Wasm linear memory achieve deterministic snapshots and cross-platform portability (including Android and browser) *by construction*, letting us adopt BizHawk's verification ergonomics without inheriting its Mono/x86_64 runtime burden.

---

## Architecture & Licensing Boundary

### 1. Hybrid Core & Waterbox Model

BizHawk pairs a single C# frontend (`EmuHawk`) with three categories of emulation cores ([BizHawk README](https://github.com/tasemulators/bizhawk)):

* **Bespoke C# `-Hawk` Cores**: `NesHawk`, `GBHawk`, `PCEHawk`, `SMSHawk`, `C64Hawk`, `ChannelFHawk`, `A7800Hawk`, `Atari2600Hawk`, `ColecoHawk`, `IntelliHawk`, `O2Hawk`, `TI83Hawk`, `VectrexHawk`, and `ZXHawk` (plus bespoke C++ `MSXHawk`).
* **Ported & Waterbox-Sandboxed Native Cores**: Accuracy-focused upstream emulators ported for TAS determinism—such as `BSNES`/`SubBSNESv115+`, `Ares64` (with N64DD), `MAME` (Arcade only), `melonDS`, `mGBA`, `Gambatte`, `SameBoy`, `Genplus-gx`, `PicoDrive`, `Encore` (Citra 3DS fork), `DSDA-Doom`, `DOSBox-X`, `Opera` (3DO), `UAE` (Amiga), `TIC-80`, and experimental `PPSSPP` (`2.11.1`). Native C/C++ cores that cannot guarantee clean savestate serialization on their own are isolated inside BizHawk's **`waterbox/`** sandbox so heap/static memory can be snapshotted deterministically.
* **`LibretroBridge`**: Optional bridge for loading Libretro cores (including Nixpkgs Libretro cores out-of-the-box via BizHawk's `default.nix`), though Libretro cores lack BizHawk's full memory-domain and TAS determinism guarantees—echoing the serialization caveats documented in [Libretro & RetroArch Core ABI Serialization Quirks](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md).

### 2. Licensing Nuance

`EmuHawk` and `DiscoHawk` (`/src`) are **MIT-licensed (Expat)**, whereas external cores and third-party components outside `/src` retain their respective upstream licenses (often GPLv2/GPLv3) ([BizHawk README](https://github.com/tasemulators/bizhawk)). Bundled BizHawk releases are therefore mixed-license distributions—never copy external core code from BizHawk into MIT/Apache-2.0 ROC Arcade hosts.

---

## Release Arc (`v2.9` → `v2.11.1` & Late-2026 `master`, 2023–2026)

| Release / Milestone | Date | Headline Cores, Determinism, Scripting & Build Changes |
| :--- | :--- | :--- |
| **`2.9`–`2.9.1`** | Apr–May 2023 | Added **`MAME` (Arcade only)**, **`Ares64`** (+ N64DD), `VirtualJaguar`, **`TIC-80`**, and subframe-capable **`SubBSNESv115+`**; replaced legacy Lua engines with **KeraLua (Lua 5.2–5.4, native integers)**; added **RetroAchievements** integration. |
| **`2.10`** (`dd23282`) | Jan 7, 2025 | Added **`Encore`** (Citra 3DS fork), **`UAE`** (Amiga), **`Stella`** (Atari 2600), and **`ChannelFHawk`**; updated `Genplus-gx` and `quickerNES`; simplified Windows prerequisites to MSVC++ redistributable only; added offline `--help` CLI option on Linux. |
| **`2.11`** (`427556b`) | Sep 20, 2025 | Added **`DSDA-Doom`** (Doom/Heretic/Hexen), **`DOSBox-X`** (DOS & early Windows), and **`Opera`** (3DO). |
| **`2.11.1`** (`bdddf4a`) | May 1, 2026 | Added experimental **`PPSSPP`** core for PlayStation Portable; fixed `DSDA-Doom` analog weapon selection; core and `EmuHawk` stability fixes. |
| **Late-2026 `master`** (`3424755`) | Oct–Dec 2026 | Bumped build SDK to **.NET SDK 10** and C# `LangVersion 14`, CI `clang` from `18` to `21`; fixed `bsnes115` Epson/Sharp RTC determinism, `dsda` Boom demo desync (`3424755`), and `encore` 3DS gyroscope determinism; added semi-automated Libretro core test script; maintained reproducible **Nix/NixOS** packaging (`default.nix`, `shell.nix`, `nixGL`, regenerated NuGet lockfiles). |

Source: [BizHawk GitHub Releases](https://github.com/TASEmulators/BizHawk/releases) and [BizHawk Repository](https://github.com/tasemulators/bizhawk).

---

## Key Capabilities & Operational Trade-Offs

### 1. Deterministic Input Movies (`.bk2`), TAStudio & Memory Domains

* **Power-On Determinism**: Given the same ROM hash (verified against BizHawk's known-good/known-bad database in the status bar), firmware hash, and core sync settings, replaying a `.bk2` input log from power-on reproduces identical frame-by-frame output and audio.
* **TAStudio Branching & Analog Editing**: Presents the entire input movie as an editable frame table with automatic savestate greenzone caching, branching timelines, and multi-row analog input editing (`Shift`/`Ctrl` frame selection + numeric/arrow/mouse-drag editing).
* **Scripting & External Tools**: Supports **Lua 5.4** scripts (loaded via GUI or CLI `--lua=/path/to/script.lua /path/to/rom`) for HUD overlays, memory-domain inspection, frame-stepping, and automated verification, plus **C#/.NET External Tools** for richer UIs when Lua GUI widgets become unwieldy.

### 2. Platform & Operational Failure Modes

1. **Strict x86_64 Windows/Linux Lock-In**: BizHawk runs on Windows 10 22H2+/11 21H2+ and x86_64 Linux via **Mono "complete"** (`glibc`, `OpenAL`, `Lua 5.4`, `lsb_release`—explicitly *not* .NET 8/10 runtime on Linux, and *not* Wine). **macOS, Android (`#355`), iOS, Apple Silicon, and WebAssembly are unsupported**, and Linux still lacks parity on some cores such as `Mupen64Plus` (`#1430`).
2. **No Version-to-Version Lua/Savestate ABI Stability**: BizHawk frequently changes Lua APIs and core sync settings between releases; downstream automation toolkits (such as bot/verification harnesses) pin exact BizHawk versions (e.g., `2.11.1`) in isolated directories ([`autocrystal`](https://github.com/w0px/autocrystal-Shiny-Hunting-Toolkit)).
3. **Manual SaveRAM Flushing Hazard**: Emulated battery-backed saves stay in host RAM until explicitly flushed (`Ctrl+S`); BizHawk's own README warns that `AutoSaveRAM` is *"extremely unreliable and not being maintained"* and may corrupt saves.
4. **Determinism Regressions in Complex Cores**: Even accuracy-first cores require continuous determinism bugfixes (e.g., 3DS gyroscope determinism, SNES Epson/Sharp RTC, and Boom demo desyncs in late-2026 `master`), proving that **external sensors, wall-clock RTCs, and unseeded RNG** are perennial desync sources.

---

## Concrete Recommendations for ROC Arcade (`#28437`)

1. **Adopt a First-Class `.roc-replay` Input-Log & Headless CI Verification Contract**: Mirror BizHawk's `.bk2` + `--lua` verification workflow by defining a compact, versioned ROC Arcade replay format storing `{cartridge_blake3, host_abi_version, initial_seed, fixed_rtc_epoch, frame_inputs[]}`. Run headless CI replay tests that assert deterministic state hashes and golden framebuffer checksums on every PR—complementing [Mesen2 Step-Back Debugger & AccuracyCoin](./mesence-221-step-back-debugger-and-accuracycoin-test-harness-for-roc-arcade-determinism-2026.md) and our [ROC Arcade Fixed-Point Determinism Contract](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md).
2. **Eliminate Waterbox-Style Sandboxing via Pure-Roc State + Wasm Linear Memory**: Because ROC Arcade cartridges are pure state-transition functions (`(State, Input, FixedDt) -> (State, AudioSamples, RenderCmds)`), snapshotting, rewinding, and TAStudio-style branching require only serializing `State` (or Wasm linear memory) without x86_64-only ELF arenas or Mono/WinForms dependencies—working identically across Linux, macOS, Windows, Android, and WebAssembly.
3. **Forbid Unfenced Wall-Clock / Sensor / Implicit SaveRAM Side Effects**: Enforce at the ROC Arcade host ABI boundary that cartridges never read wall-clock time, host entropy, or unbuffered gyro/sensor floats directly (all time/RNG/sensor readings enter as quantized per-frame input fields) and that cartridge save slots commit atomically per checkpoint rather than relying on fragile shutdown flushes.
4. **Expose a Read-Only Inspector & Frame-Step Hook**: Provide a lightweight host-side debug protocol (memory/state-tree inspection, frame-step, input override, HUD overlay) so developers can build TAS/QA scripts or automated playthrough bots in Roc, Rust, or Lua without mutating game code.

---

## Related Research Catalog Entries

* [Mesen2 2.2.1 Step-Back Debugger and AccuracyCoin Test Harness for ROC Arcade Determinism (2026)](./mesence-221-step-back-debugger-and-accuracycoin-test-harness-for-roc-arcade-determinism-2026.md)
* [Libretro and RetroArch Core ABI (2025–2026): `retro_serialize` Quirks, Run-Ahead Latency, and Arcade Frontend Patterns](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md)
* [MAME 0.285 to 0.289 and FBNeo/Fightcade (2026): C++20, Lua Plugins, CHD Preservation, and GGPO Arcade Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
* [ROC Arcade Fixed-Point Determinism and Audio Rewind Contract](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)
* [ares v144 to v148 (2025–2026 Refresh): SDL3 Default, CHD, C++20, parallel-RDP, and Windows ARM64 Preservation](./ares-v144-to-v148-2025-2026-refresh-sdl3-default-chd-cpp20-parallel-rdp-and-windows-arm64-preservation-2026.md)

## Primary Sources

* [GitHub Repository: `TASEmulators/BizHawk`](https://github.com/tasemulators/bizhawk)
* [GitHub Releases: `TASEmulators/BizHawk` (`2.9`–`2.11.1`)](https://github.com/TASEmulators/BizHawk/releases)
* [BizHawk Lua/CLI Verification Example: `Linn1024/zero-tolerance-link`](https://github.com/Linn1024/zero-tolerance-link)
* [BizHawk Version-Pinning & Automation Example: `w0px/autocrystal-Shiny-Hunting-Toolkit`](https://github.com/w0px/autocrystal-Shiny-Hunting-Toolkit)
