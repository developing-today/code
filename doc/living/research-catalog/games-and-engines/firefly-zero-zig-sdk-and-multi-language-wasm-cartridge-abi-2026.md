---
title: "Firefly Zero Multi-Language Wasm Cartridge ABI & Zig/Rust SDKs (2026)"
lane: "games-and-engines"
batch: "lane1-b062"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
tags:
  - "firefly-zero"
  - "wasm"
  - "zig"
  - "rust"
  - "cartridge-abi"
  - "fantasy-console"
---

# Firefly Zero Multi-Language Wasm Cartridge ABI & Zig/Rust SDKs (2026)

## Executive Summary

**Firefly Zero** separates its fantasy handheld stack into a clean three-layer architecture: an entry point (**`firefly-emulator`** on desktop or **`firefly-main`** on hardware), the Rust-based **`firefly-runtime`** (which executes WebAssembly guest binaries, exposes host functions, and manages cartridge state), and **`firefly-hal`** for hardware abstraction ([firefly-runtime](https://github.com/firefly-zero/firefly-runtime), [firefly-zero org](https://github.com/firefly-zero)). Because the cartridge contract is a narrow, language-agnostic WebAssembly host-function ABI plus a declarative **`firefly.toml`** manifest, Firefly Zero sustains official first-party SDKs across **Rust** (`firefly-rust`), **Zig** (`firefly-zig`, actively updated in Dec 2026), **Go** (`firefly-go` via TinyGo), **MoonBit** (`firefly-moon`), **C/C++** (`wasi-sdk`), and **AssemblyScript** (`firefly-as`) ([firefly-zero org](https://github.com/firefly-zero), [firefly-rust](https://github.com/firefly-zero/firefly-rust)).

This note deepens our earlier overview in [WASM-4 & Firefly Zero (2025–2026)](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md) and [WASM-4 & Firefly Zero Cartridge ABI Lessons for ROC Arcade](./wasm-4-and-firefly-zero-cartridge-abi-lessons-for-roc-arcade.md) by examining the exact manifest contract, SDK ergonomics, and runtime safety/debugging guards that **ROC Arcade (`#28437`)** can adopt.

## Architecture & Multi-Language SDK Matrix

| SDK / Toolchain            | Core Mechanism                                 | Notable Configuration & Footprint Controls                                                                                                                                                                                        |
| -------------------------- | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`firefly-rust`**         | `#![no_std]` default; optional `std` & `alloc` | Supports `talc` global allocator feature, `firefly-toml` compile-time macro, `nalgebra`/`mint` math interop, and explicit binary-size warnings around `panic-info` ([firefly-rust](https://github.com/firefly-zero/firefly-rust)) |
| **`firefly-zig`**          | Native Zig Wasm target via `build.zig`         | Actively maintained through Dec 2026; exposes low-level host calls cleanly with zero GC overhead ([firefly-zero org](https://github.com/firefly-zero))                                                                            |
| **`firefly-go`**           | `tinygo` + custom `target.json`                | Targets compact Wasm output without full Go runtime bloat                                                                                                                                                                         |
| **`firefly-moon`**         | MoonBit Wasm backend                           | Functional/typed language path with tiny Wasm codegen                                                                                                                                                                             |
| **C/C++ & AssemblyScript** | `wasi-sdk` / `firefly-as`                      | Standard C/C++ and TypeScript-like guest compilation                                                                                                                                                                              |

## Cartridge Manifest (`firefly.toml`) Contract

The **`firefly.toml`** manifest acts as a single source of truth for building, signing, packaging, and asset ingestion ([Firefly Zero Config Docs](https://docs.fireflyzero.com/dev/config/)):

- **Identity & Build**: `author_id` (used for signature validation), `lang`, `compile_args`, and `stack_size` (defaults to **`16384` bytes / 16 KiB**).
- **Gameplay Metadata**: `badges`, `boards` (leaderboards), `palettes`, and **`cheats`** (maps numeric cheat codes invoked via CLI `ff runtime cheat` to guest callbacks).
- **Reproducible Asset Pipeline (`[files]`)**: Supports optional remote `url` fetching verified by **`sha256`** checksums, plus automatic conversion of PNG assets into Firefly's native image format unless `copy = true` is explicitly set.

## Runtime Safety, Determinism & Debugging Guards

Firefly Zero's runtime pairs strict execution bounds with developer-friendly diagnostics ([Firefly Zero Debugging Docs](https://docs.fireflyzero.com/dev/debugging/)):

1. **Per-Callback WebAssembly Fuel Limit**: Every guest callback runs under a bounded Wasm fuel budget. Infinite loops or runaway frames terminate cleanly with `error calling boot: all fuel consumed by WebAssembly` rather than wedging the handheld or desktop emulator.
2. **Deterministic vs. Unpredictable RNG**: `get_random` is unpredictable by default (including in multiplayer sessions), while **`set_seed`** locks the generator for deterministic replays, automated tests, or bug reproduction.
3. **Cross-SDK Telemetry & Inspection**:
   - `log_debug` is exposed uniformly across all language SDKs.
   - Live **`cpu`** telemetry reports `lag`, `busy`, and `idle` slices per frame.
   - Live **`memory`** telemetry exposes the **`floor`** metric (address of the last non-zero byte in linear memory) to spot allocator growth and leaks immediately.
   - Standard Wasm tooling (`wasm2wat` from `wabt`) works out of the box on compiled cartridge binaries.

## Design Lessons for ROC Arcade (`#28437`)

Comparing Firefly Zero's ABI to our [WASM-4-Inspired Memory-Mapped Cartridge ABI](./roc-arcade-wasm4-inspired-memory-mapped-cartridge-abi.md) highlights four concrete upgrades for ROC Arcade:

- **Fuel-Bounded Callbacks**: Enforce per-tick Wasm fuel limits in the ROC Arcade host so buggy or untrusted student/community cartridges fail safely with a structured trap instead of hanging the runner.
- **Declarative Asset Hashing & Auto-Conversion**: Mirror `firefly.toml`'s `[files]` (`sha256` + format conversion) in the ROC Arcade cartridge manifest so PNG spritesheets (e.g., from [picoCAD 2](./picocad-2-mar-2026-and-low-poly-fantasy-3d-asset-pipelines-2026.md)) pack reproducibly.
- **Explicit Stack Budget & Memory Floor Telemetry**: Expose a configurable `stack_size` (16 KiB default) and a `memory floor` + `cpu (lag/busy/idle)` HUD overlay in the desktop emulator.
- **Built-In Cheat/Test Hook Table**: A manifest-declared `cheats` callback table gives automated QA and arcade kiosk operators deterministic state jumps without compiling debug-only ROMs.

See also the paired starter draft: [Firefly Zero Zig SDK & Wasm Cartridge Host ABI for ROC Arcade (Starter)](./firefly-zero-zig-sdk-and-wasm-cartridge-host-abi-for-roc-arcade-starter.md).

## References

- [firefly-zero/firefly-runtime on GitHub](https://github.com/firefly-zero/firefly-runtime)
- [firefly-zero Organization on GitHub](https://github.com/firefly-zero)
- [firefly-zero/firefly-rust on GitHub](https://github.com/firefly-zero/firefly-rust)
- [Firefly Zero Cartridge Configuration (`firefly.toml`)](https://docs.fireflyzero.com/dev/config/)
- [Firefly Zero Debugging & Telemetry Docs](https://docs.fireflyzero.com/dev/debugging/)
