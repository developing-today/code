---
title: "MEG-4 Fantasy Console & Soluna (Sokol + Lua): Minimal 2D/Retro Game Runtimes (2026)"
lane: "games-and-engines"
batch: "lane1-b064"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
tags:
  - "meg-4"
  - "soluna"
  - "sokol"
  - "fantasy-console"
  - "lua"
  - "wasm"
---

# MEG-4 Fantasy Console & Soluna (Sokol + Lua): Minimal 2D/Retro Game Runtimes (2026)

## Executive Summary

Two contrasting minimalist C/Lua ecosystems illustrate the edges of lightweight 2D game architecture in 2026:

1. **MEG-4 (`bztsrc@gitlab`)**: A **GPLv3+**, dependency-free virtual fantasy console that supports **C, BASIC, Assembly, and Lua**, imports **PICO-8 and TIC-80 cartridges** alongside PNG, Amiga MOD, MIDI, Tiled TMX, and BDF assets, runs in the browser (Wasm), on desktop Linux/Windows/macOS, on Raspberry Pi OS, or **bare-metal Raspberry Pi without an operating system**, and is also ported to **Sokol** ([MEG-4 User Manual](https://bztsrc.gitlab.io/meg4/manual_en.html), [MEG-4 Raspberry Pi Announcement](https://forums.raspberrypi.com/viewtopic.php?t=353261), [floooh/sokol](https://github.com/floooh/sokol)).
2. **Soluna (`cloudwu/soluna`)**: A minimal 2D Lua game framework built directly on **Sokol** (`Sokol + Lua = Soluna`) by `@cloudwu`, backing shipped 2D titles such as _Deep Future_ and _Solar Storm_ without a heavyweight scene-graph editor ([cloudwu/soluna](https://github.com/cloudwu/soluna), [floooh/sokol](https://github.com/floooh/sokol)).

Compared against [Picotron 0.3 Beta](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md), [TIC-80 1.4.1 WebGPU/Sokol](./tic-80-141-webgpu-player-sokol-wasm-pcm-channel-and-zig-017-2026.md), and [WASM-4 / Firefly Zero](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md), MEG-4 and Soluna highlight two key design axes for ROC Arcade (`#28437`): **strict dependency-free portability** (down to bare-metal SBCs) vs. **thin Sokol C-header host + high-level scripting**.

## Architectural Comparison: MEG-4 vs. Soluna vs. TIC-80 / WASM-4

| Dimension              | MEG-4 (`bztsrc`)                                                                 | Soluna (`cloudwu/soluna`)                             | TIC-80 / WASM-4                                        |
| ---------------------- | -------------------------------------------------------------------------------- | ----------------------------------------------------- | ------------------------------------------------------ |
| License                | **GPLv3+** (copyleft)                                                            | Open source (Sokol zlib/MIT + Lua MIT)                | MIT (TIC-80) / ISC (WASM-4)                            |
| Guest Languages        | **C, BASIC, Assembly, Lua**                                                      | **Lua**                                               | Multi-lang scripting (TIC-80) / any Wasm lang (WASM-4) |
| Host / Rendering Layer | Dependency-free C89 core (browser Wasm, desktop, Sokol port, **bare-metal RPi**) | **Sokol** (`sokol_gfx` / `sokol_app` / `sokol_audio`) | SDL / Sokol WebGPU (TIC-80) / tiny Wasm host (WASM-4)  |
| Asset & Cart Interop   | Imports **PICO-8 & TIC-80 carts**, PNG, Amiga MOD, MIDI, Tiled TMX, BDF          | Standard 2D Lua framework assets                      | `.tic` / PNG chunks (TIC-80); 64 KiB `.wasm` (WASM-4)  |
| Hardware / GPIO        | Native Linux `/dev/gpiochipX` `ioctl` (zero `wiringpi` dep)                      | General desktop + web targets                         | Sandbox-first; no direct GPIO                          |

Sources: [MEG-4 User Manual](https://bztsrc.gitlab.io/meg4/manual_en.html), [MEG-4 Raspberry Pi Announcement](https://forums.raspberrypi.com/viewtopic.php?t=353261), [cloudwu/soluna](https://github.com/cloudwu/soluna), [floooh/sokol](https://github.com/floooh/sokol).

## Technical Deep Dive

### 1. MEG-4's Dependency-Free & Multi-Cartridge Design

MEG-4 takes portability to an extreme: it avoids third-party libraries (even rewriting its Raspberry Pi GPIO API from `sysfs` to kernel `/dev/gpiochipX` `ioctl` to stay independent of deprecated `wiringpi`), ships a built-in help manual and `advcomp` adventure-game toolchain, and can boot bare-metal on Raspberry Pi hardware without Linux ([MEG-4 Raspberry Pi Announcement](https://forums.raspberrypi.com/viewtopic.php?t=353261), [MEG-4 Adventure Games](https://bztsrc.gitlab.io/meg4_advgame/)). Its ability to import PICO-8 and TIC-80 cartridges alongside Tiled TMX maps and Amiga MOD/MIDI trackers makes it an interesting reference for cross-ecosystem asset ingestion—though its **GPLv3+** license restricts embedding MEG-4's runtime directly into permissively licensed hosts.

### 2. Soluna's "Sokol + Scripting" Thin-Host Pattern

Rather than building a virtual console with fixed RAM/palette walls, **Soluna** pairs `floooh/sokol`'s standalone C99 headers directly with **Lua**, keeping the native host small enough to run smoothly on desktop and WebAssembly while letting game authors iterate rapidly in Lua ([cloudwu/soluna](https://github.com/cloudwu/soluna), [floooh/sokol](https://github.com/floooh/sokol)). This mirrors the exact architecture we evaluated in [Sokol Vulkan Resource Views & Hosts](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md) and [Miniquad vs. wgpu & Sokol](./miniquad-thin-wasm-bridge-vs-wgpu-and-sokol-for-roc-arcade-host-2026.md).

## Relevance to ROC Arcade (`#28437`)

- **Thin Host Pattern**: Soluna validates pairing a thin **Sokol** C/Zig host with a high-level guest language—the same split a **Sokol + Roc** ROC Arcade host uses; see [Soluna Sokol-Host & MEG-4 Asset-Importer Lessons for ROC Arcade (Starter)](./soluna-sokol-host-and-meg-4-asset-importer-for-roc-arcade-starter.md).
- **Licensing Boundary**: Keep MEG-4 as an architectural reference (TMX/MOD/BDF import conventions and `/dev/gpiochipX` cabinet button I/O) rather than a code dependency due to GPLv3+.

## References

- [MEG-4 User's Manual](https://bztsrc.gitlab.io/meg4/manual_en.html)
- [MEG-4 Adventure Games (`advcomp`)](https://bztsrc.gitlab.io/meg4_advgame/)
- [MEG-4 Official Announcement & GPIO Discussion — Raspberry Pi Forums](https://forums.raspberrypi.com/viewtopic.php?t=353261)
- [cloudwu/soluna — GitHub](https://github.com/cloudwu/soluna)
- [floooh/sokol — GitHub](https://github.com/floooh/sokol)
