# SameBoy 1.0 to 1.0.5 (2025–2026): BESS Portable Save States, `make lib` C ABI, Band-Limited 2 MHz Audio & Expat/MIT License Boundary vs. mGBA and MesenCE for ROC Arcade

- **Catalog Lane:** Games & Engines (`research-library-lane1-b126-v1`)
- **Status:** Living research reference (late-December 2026 audit)
- **Tracking:** `Refs #20785`, `Refs #28437`
- **Scope:** Architecture, release evolution (`v1.0` through `v1.0.5`, March 2025 – November 2026), **BESS (Best Effort Save State) v1.1** open specification, `make lib` C/C++ library ABI, band-limited audio synthesis, licensing boundaries, failure modes, and concrete architectural lessons for the **ROC Arcade Catalog (`#28437`)**, `doc/roc-arcade-program/`, and `id` / `launchpad` hosts.

## Executive Summary

**SameBoy** (`LIJI32/SameBoy`, authored by Lior Halphon) is the reference cycle-accurate Game Boy (DMG), Game Boy Color (CGB), and Super Game Boy (SGB/SGB2) emulator written in portable C, shipping with reverse-engineered open-source boot ROMs and an integrated source-level debugger ([SameBoy Releases](https://github.com/LIJI32/SameBoy/releases), [Libretro SameBoy Docs](https://docs.libretro.com/library/sameboy/)). Across its **v1.0 to v1.0.5** cycle (March 15, 2025 – November 2, 2026), four properties make SameBoy unusually instructive for ROC Arcade compared to GPL-licensed emulators:

1. **BESS (Best Effort Save State) solves dual-tier snapshot portability without duplicating RAM.** Rather than forcing a choice between an exact cycle-timing internal save state (needed for rollback/run-ahead) and a portable cross-host save state, BESS appends a lightweight structured footer (`NAME`, `INFO`, `CORE`, optional `XOAM`, `END `) whose `CORE` block stores **absolute file offsets** pointing directly back into the native save state's RAM/VRAM/OAM/palette buffers ([SameBoy BESS.md](https://github.com/LIJI32/SameBoy/blob/master/BESS.md)). In `v1.0.5` (November 2, 2026), SameBoy extended BESS serialization to cover Game Boy Camera and rumble states as well ([SameBoy Releases](https://github.com/LIJI32/SameBoy/releases)).
2. **Embeddable C/C++ Library ABI (`make lib`) with Modular Feature Stripping (`DISABLE_*`).** `v1.0` added dynamic library output alongside static library output (including Windows DLL support, where static builds remain unsupported), `v1.0.2` made headers compatible with ANSI C and C++ compilation modes and enabled `DISABLE_*` flags on `make lib` plus a dedicated `headers` target, and `v1.0.3`–`v1.0.5` hardened thread-safe key-state APIs and logging error attributes ([SameBoy Changelog](https://sameboy.github.io/changelog/)).
3. **Band-Limited Synthesis & 2 MHz Libretro Audio Separation.** `v1.0` replaced SameBoy's legacy box filter with **band-limited synthesis** across all frontends, and `v1.0.1` shifted the libretro core to render native **2 MHz audio** while delegating resampling to the frontend (except Wii U), eliminating double-resampling artifacts ([SameBoy Releases](https://github.com/LIJI32/SameBoy/releases)).
4. **Permissive Expat (MIT) Core License with an Explicit Directory Carve-Out.** The core, boot ROMs, SDL, Cocoa, and libretro code are **Expat (MIT)** licensed, explicitly excluding the `iOS` and `HexFiend` directories ([SameBoy LICENSE](https://github.com/LIJI32/SameBoy/blob/master/LICENSE)). Any ROC Arcade or Nix packaging reuse must isolate the MIT core/SDL/libretro tree and never vendor the excluded `iOS`/`HexFiend` directories.

## Release Timeline & Verified Evolution (`v1.0` – `v1.0.5`, 2025–2026)

| Version    | Release Date | Commit    | Key Verified Changes                                                                                                                                                                                                                                                                                                                                                                                                                  |
| :--------- | :----------- | :-------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **v1.0**   | Mar 15, 2025 | `a659de9` | Band-limited audio synthesis replacing box filter; `make lib` dynamic + static builds (Windows dynamic supported); thread/context safety assertions; CGB revisions 0–C graduated from Experimental; PPU fetcher, OAM, SCX write-conflict, WX=166, and double-speed LYC/window accuracy fixes; watchOS frontend, notarized Cocoa, XDG Thumbnails API ([SameBoy Releases](https://github.com/LIJI32/SameBoy/releases)).                 |
| **v1.0.1** | Apr 4, 2025  | `0fc08d9` | Libretro audio rendered at native 2 MHz (frontend resamples); newly discovered `$FF75` register named `rPGB` in debugger; watchpoint type (`r`/`w`/`rw`) surfaced; Windows `sameboy.exe` + `sameboy_debugger.exe` merged with `Ctrl+C` async break; MSVC runtime dependency removed (`msvcrt.dll`); faux-analog PWM D-pad option; dual-audio link cable in libretro ([SameBoy Releases](https://github.com/LIJI32/SameBoy/releases)). |
| **v1.0.2** | Aug 3, 2025  | `5b88346` | ANSI C and C++ header compatibility; `DISABLE_*` flags supported when building `make lib` subsets + new `headers` target; clean builds without RGBDS when using prebuilt boot ROMs; logging API error/warning attribute flags ([SameBoy Changelog](https://sameboy.github.io/changelog/)).                                                                                                                                            |
| **v1.0.3** | Mar 4, 2026  | `208ba4a` | Maintenance & accuracy updates; backward compatibility preserved for SameBoy `>= 0.14.3` and BESS save states ([SameBoy Releases](https://github.com/LIJI32/SameBoy/releases)).                                                                                                                                                                                                                                                       |
| **v1.0.4** | Oct 9, 2026  | `98da08c` | Libretro API extensions for extra metadata and portable battery saves; updated CRT scaling filter; iOS 27 and iPhone Duo support; thread-safe key-state APIs ([SameBoy Changelog](https://sameboy.github.io/changelog/)).                                                                                                                                                                                                             |
| **v1.0.5** | Nov 2, 2026  | `ea667ad` | **Camera and rumble states BESS-serialized**; improved Game Boy Printer state serialization; Game Genie & overlapping 16-bit cheat search fixes; `0x` hex prefix in debugger/Memory Viewer; Cocoa VRAM Viewer tab shortcuts (`^1`–`^4`) ([SameBoy Releases](https://github.com/LIJI32/SameBoy/releases)).                                                                                                                             |

## Architecture Deep Dive

### 1. BESS (Best Effort Save State) v1.1 Specification

BESS ([SameBoy BESS.md](https://github.com/LIJI32/SameBoy/blob/master/BESS.md)) is an open, append-only footer convention that lets a single save-state file serve two distinct consumers simultaneously:

- **Native consumer (same emulator/version):** Reads the full internal struct from byte `0`, preserving exact T-cycle/M-cycle PPU fetcher state, audio pipeline phase, and run-ahead/rollback determinism.
- **Portable consumer (different emulator or newer major version):** Seeks to the end-of-file BESS footer and parses a sequence of tagged chunks:
  - **`NAME`** (optional): Producer emulator identifier.
  - **`INFO`** (optional, before `CORE`, after `NAME`): Source ROM title/checksum metadata to prevent restoring a state onto the wrong cartridge.
  - **`CORE`** (required, `0xD0` bytes; implementations must ignore excess trailing bytes for forward compatibility):
    - `0x00`–`0x03`: 16-bit major and minor BESS version (`1.1` — reject incompatible major, attempt newer minor).
    - `0x04`–`0x07`: 4-character ASCII hardware model ID (`G` DMG/MGB, `S` SGB NTSC/PAL/SGB2, `C` CGB/GBA; second byte model, third byte silicon revision `0`/`A`–`E` or space, fourth byte padding space).
    - `0x18` (`128` bytes): Memory-mapped I/O register image written as-is (ignoring unused registers/bits; `KEY0` at `FF4C` bit 2 encodes DMG vs. CGB mode).
    - **Zero-copy buffer descriptors** (e.g., object palettes length `0x40` and absolute file offset at `0xCC`, alongside WRAM/VRAM/OAM/ERAM descriptors): Large memory regions are **referenced by absolute file offset into the native save state** rather than copied twice.
  - **`XOAM`** (optional, `0x60` bytes): Extra OAM range (`0xFEA0`–`0xFEFF`).
  - **Peripheral blocks (`v1.0.5`)**: Camera and rumble state blocks added to BESS serialization in SameBoy `1.0.5`, plus improved Game Boy Printer serialization.
  - **`END `** (required, length `0`): Terminates the BESS stream.

Forward compatibility is built into the parser contract: implementations must skip unknown block tags without enforcing strict ordering on unrecognized blocks.

### 2. Core Accuracy, Open-Source Boot ROMs & Audio Pipeline

- **Cycle-Level Hardware Modeling:** SameBoy models per-revision silicon quirks across DMG-0/A/B/C and CGB-0/A/B/C/D/E (revisions 0–C graduated from experimental in `v1.0`), including PPU fetcher timings, OAM accessibility windows, `SCX` mid-scanline write conflicts, `WX=166` pre-CGB behavior, `LCDC OBJ_EN` conflicts, double-speed `LYC`/window edge cases, and the newly documented `$FF75` (`rPGB`) register ([SameBoy Releases](https://github.com/LIJI32/SameBoy/releases)).
- **Built-In Open-Source Boot ROMs:** Unlike emulators that require copyrighted Nintendo BIOS dumps for accurate boot/palette initialization, SameBoy ships clean-room open-source DMG, CGB, AGB, and SGB boot ROMs baked directly into the core (and overridable via the frontend system directory in RetroArch) ([Libretro SameBoy Docs](https://docs.libretro.com/library/sameboy/)). Since `v1.0.2`, prebuilt boot ROMs eliminate the build-time RGBDS dependency when packaging downstream.
- **Audio Architecture:** Replacing the box filter with **band-limited synthesis** (`v1.0`) eliminates ultrasonic aliasing on Game Boy pulse/wave/noise channels. In libretro (`v1.0.1`), rendering raw 2 MHz audio and letting the host resample avoids cascading low-pass distortion—a useful reference for ROC Arcade's own host-vs-cartridge audio boundary.

### 3. `make lib` C/C++ ABI & Link-Cable Multi-Instance Pattern

- **Embeddable C ABI:** `make lib` builds `libSameBoy` as either a static or dynamic library (dynamic supported on Windows, Linux, macOS; ANSI C and C++ header-clean since `v1.0.2`), with `DISABLE_*` compile flags allowing downstream hosts to strip debugger, cheat, or unused peripheral code for smaller binaries.
- **Thread-Safe Host Boundaries:** `v1.0` added core thread/context safety assertions and `v1.0.4`–`v1.0.5` finalized thread-safe key-state APIs and up-to-date camera callback flags, making it safe to run the emulation core on a dedicated worker thread while an SDL3/wgpu UI thread polls input.
- **Single-Cart & Dual-Cart Link Cable:** In the libretro core, two Game Boy instances can run in lockstep via the Subsystem API (using separate `.srm` and `.srm.2` battery saves, with dual audio selectable since `v1.0.1`), demonstrating deterministic multi-instance host scheduling without network sockets ([Libretro SameBoy Docs](https://docs.libretro.com/library/sameboy/)).

## Trade-Offs, Failure Modes & License Boundaries

- **CPU Cost vs. Accuracy:** SameBoy's cycle-accurate PPU/APU modeling and 2 MHz audio path consume materially more single-thread CPU than scanline-oriented emulators (such as Gambatte or mGBA's GB mode). Under run-ahead (2+ speculative frames) or dual-instance link-cable mode on low-power ARM handhelds or Wasm, frame-time headroom shrinks rapidly.
- **BESS Is "Best Effort," Not Rollback-Deterministic:** BESS intentionally omits sub-scanline/T-cycle internal pipeline state so heterogeneous emulators can interoperate. Loading a BESS footer restores casual gameplay cleanly across emulators, but **must never be used as a GGPO/GGRS rollback or TAS sync snapshot**—native full-state buffers remain mandatory for deterministic replay.
- **Licensing Trap (`iOS/` and `HexFiend/` Exclusion):** SameBoy's `LICENSE` explicitly scopes the Expat (MIT) license to _"All files and directories in this repository, except for the iOS and HexFiend directories"_ ([SameBoy LICENSE](https://github.com/LIJI32/SameBoy/blob/master/LICENSE)). Automated Nix/vendoring scripts that mirror the whole repository without stripping `iOS/` and `HexFiend/` risk mixing non-MIT code into permissive trees.
- **Static Windows Builds Unsupported:** `make lib` supports Windows only as a dynamic library (`.dll`), not a static `.lib`, and Windows builds switched in `v1.0.2` to require Git Bash + Make rather than GNUWin ([SameBoy Changelog](https://sameboy.github.io/changelog/)).
- **Wasm & Android Packaging:** SameBoy does not ship an official first-party Android APK or Wasm package (unlike its official macOS/iOS/watchOS/Windows/SDL builds); Android and browser targets consume SameBoy primarily via the **libretro core** (e.g., RetroArch Android/Emscripten) or custom `make lib` C-ABI bindings compiled with Clang/Emscripten + `DISABLE_*` stripping.

## Comparative Matrix: SameBoy 1.0.5 vs. Peer Game Boy & Cartridge Ecosystems

| Dimension                  | SameBoy 1.0.5 (Nov 2026)                                      | mGBA 0.10.5–0.11                     | MesenCE 2.2.1 (Mesen2 fork)          | GB Studio 4.3.x / GBDK-2020                |
| :------------------------- | :------------------------------------------------------------ | :----------------------------------- | :----------------------------------- | :----------------------------------------- |
| **Core License**           | **Expat (MIT)** (excl. `iOS/`, `HexFiend/`)                   | MPL-2.0                              | GPLv3                                | MIT (editor/runtime) / GPL-mixed toolchain |
| **Systems**                | DMG, MGB, CGB (rev 0–E), SGB/SGB2                             | GBA (primary), GB/GBC                | NES, SNES, GB/GBC, PCE, SMS, WS, GBA | Authoring IDE -> GB/GBC ROMs (GBVM)        |
| **Save-State Portability** | Native + **BESS v1.1** zero-copy footer (incl. camera/rumble) | Native + **savestate-in-PNG** & BESS | Native + step-back rewind + BESS     | Standard SRAM / emulator states            |
| **Embeddable C Library**   | **`make lib`** (static/shared, ANSI C/C++, `DISABLE_*`)       | `libmgba` C library                  | Monolithic C++/C# app + libretro     | Exports ROM / Web HTML5                    |
| **Boot ROMs**              | Built-in clean-room open-source DMG/CGB/SGB                   | Built-in HLE / optional BIOS         | Optional / HLE                       | Built into ROM / emulator                  |
| **Debugger & Testing**     | Built-in CLI/GUI async debugger, watchpoints (`r`/`w`/`rw`)   | GDB stub + Lua scripting             | Step-back trace debugger + Lua       | Built-in GBVM / tilemap debugger           |

Related catalog references: [mGBA 0.10.5–0.11](./mgba-0105-to-011-2025-2026-gba-gb-accuracy-savestate-in-png-lua-scripting-gdb-stub-and-bus-factor-lessons-2026.md), [Mesen2 to MesenCE 2.1.0–2.2.1](./mesen2-to-mesence-210-to-221-2025-2026-community-fork-cycle-accurate-multi-system-debugger-and-gb-link-cable-2026.md), [GB Studio 4.2–4.3.2](./gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md), [GBDK-2020 4.4 & RGBDS](./gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md), [Libretro & RetroArch Core ABI](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md), and [ROC Arcade WASM-4-Inspired Cartridge ABI](./roc-arcade-wasm4-inspired-memory-mapped-cartridge-abi.md).

## Concrete Relevance to `developing-today/code` & ROC Arcade (`#28437`)

1. **Dual-Layer Cartridge Save States (BESS Pattern for ROC Arcade):** Adopt SameBoy's BESS zero-copy footer pattern for ROC Arcade cartridge snapshots: keep the leading payload as the exact, fixed-size binary state required for GGRS rollback and run-ahead, and append a versioned, forward-compatible canonical footer (`INFO` cartridge hash + `CORE` schema major/minor + byte offsets into logical game RAM) so player save states survive host upgrades and cross-host migration (desktop <-> Android <-> Wasm).
2. **Permissive MIT Reference Core for Homebrew Validation:** Because SameBoy's core and open-source boot ROMs are Expat (MIT) licensed and build cleanly as a stripped C library (`make lib` + `DISABLE_*` without RGBDS), `doc/roc-arcade-program/` can legally embed or wrap `libSameBoy` in CI/Nix harnesses to test Game Boy/GBC-targeted arcade cartridges—provided the packaging script explicitly excludes `iOS/` and `HexFiend/`.
3. **Host-Managed Resampling & Thread-Safe Input Contract:** SameBoy `v1.0.1`–`v1.0.4`'s separation of native-rate core synthesis from host resampling, paired with explicit thread-safe input state and context-safety assertions, maps cleanly onto ROC Arcade's host-guest boundary (`id` Android + desktop + Wasm hosts).
4. **Watchpoint & Async Break Ergonomics:** Exposing explicit read/write/read-write watchpoint types and non-blocking debugger pause (`Ctrl+C` without freezing the host window) is a lightweight high-leverage feature for ROC Arcade's cartridge developer shell.

## Primary Sources & Verification Notes

- **Verified Primary Sources:**
  - [SameBoy GitHub Releases (`v1.0` – `v1.0.5`, Mar 2025 – Nov 2, 2026)](https://github.com/LIJI32/SameBoy/releases)
  - [SameBoy Official Changelog](https://sameboy.github.io/changelog/)
  - [SameBoy BESS (Best Effort Save State) Specification (`BESS.md`)](https://github.com/LIJI32/SameBoy/blob/master/BESS.md)
  - [SameBoy License (`LICENSE` — Expat/MIT with `iOS`/`HexFiend` exclusion)](https://github.com/LIJI32/SameBoy/blob/master/LICENSE)
  - [SameBoy Official Downloads Archive](https://sameboy.github.io/downloads/)
  - [Libretro SameBoy Core Documentation](https://docs.libretro.com/library/sameboy/)
- **Open Verification Gaps:** Exact cycle-count CPU overhead of SameBoy `1.0.5` under Emscripten Wasm32 and Android ARM64 (with `DISABLE_*` stripping enabled) vs. mGBA/Gambatte was not benchmarked locally in this producer-only run and should be measured on target hardware before adopting `libSameBoy` for mobile run-ahead.
