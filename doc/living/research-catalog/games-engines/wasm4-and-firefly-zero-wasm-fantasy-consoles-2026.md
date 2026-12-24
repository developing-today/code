---
slug: wasm4-and-firefly-zero-wasm-fantasy-consoles-2026
title: "WASM-4 & Firefly Zero: WebAssembly Fantasy Consoles (64 KB Carts, Rollback Netplay & wasmi Microcontrollers)"
category: games-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - wasm4-roc-cartridge-abi-prototype.md
  - ../crosscutting/latency-ladder.md
---

# `WASM-4` & `Firefly Zero`: WebAssembly Fantasy Consoles (64 KB Carts, Rollback Netplay & `wasmi` Microcontrollers)

## Summary

**WASM-4** and its hardware-targeted descendant **Firefly Zero** prove that WebAssembly is an ideal language-agnostic cartridge ABI—eliminating HTML/JS glue code, enabling **automatic rollback netplay** via deterministic 64 KB linear-memory snapshots, and running unmodified `.wasm` cartridges everywhere from browsers to **196 KB RAM microcontrollers** via Rust + `wasmi`.

## Architecture & Evolution

- **`WASM-4` Hardware Contract (`github.com/aduros/wasm4`)**:
  - **Display & Audio**: `160x160` 4-color framebuffer at `60 Hz`; 4 chiptune channels (2 pulse, 1 triangle, 1 noise).
  - **Memory & Storage**: Strict **64 KB linear RAM** with memory-mapped I/O (framebuffer, palette, 4 gamepads, keyboard/mouse/touch), **64 KB max cartridge `.wasm` size**, and `1024 B` persistent disk storage.
  - **Zero-Glue Automatic Netplay**: Because the entire machine state fits inside a fixed 64 KB linear memory buffer, WASM-4's runtime provides save states and **rollback netcode** out of the box for any local multiplayer game without game-code changes.
  - **Language Agnosticism**: First-class templates for Rust, Zig, Go/TinyGo, C/C++, AssemblyScript, Nim, Odin, D, Nelua, and WAT.
- **From `WASM-4` -> `Gamgee` -> `Firefly Zero` (`blog.fireflyzero.com`)**:
  - Inspired by running WASM-4 cartridges on physical hardware (`Gamgee` proof-of-concept running Rust + **`wasmi`** on an Adafruit PyBadge with **196 KB RAM** and a `180x148` TFT display, Feb 2024), **Firefly Zero** (launched Mar 2024) evolved the concept into an open-source WebAssembly handheld with multiplayer and TinyGo/Rust pure-Wasm targets.

## Design Trade-Offs & Failure Modes

- **Fixed Linear-Memory Growth Pitfall**: In WASM-4, growing WebAssembly linear memory beyond the fixed 64 KB contract invalidates cached host memory views (`this.memory`), breaking allocators that call `memory.grow`—cartridges must stay strictly within static/bump-allocated memory.
- **Ultra-Minimal Graphics Floor**: 4-color 160x160 pixel budgets force tight design discipline, making WASM-4 ideal for arcade micro-games and jams but unsuitable for rich UI or high-resolution 2D/3D engines.

## Cross-Platform, Wasm & Android Implications

- A tiny C or Rust/`wasmi` host runs identical `.wasm` cartridges natively on Linux, macOS, Windows, Android, browsers, and embedded MCUs with deterministic sandboxing (no out-of-bounds memory access or uninitialized garbage reads).

## Concrete Relevance to `developing-today/code`

- **ROC Arcade Catalog (`#28437`)**: WASM-4's **fixed-memory-ABI + automatic host rollback netplay** is the gold-standard blueprint for **[a pure Roc `.wasm` arcade cartridge ABI](wasm4-roc-cartridge-abi-prototype.md)** where the host owns framebuffer, audio, and rollback snapshots while Roc owns pure game logic.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: WASM-4 specs (`160x160` 4-color `60 Hz`, 64 KB RAM, 64 KB cart limit, 1024 B disk, 2 pulse + 1 triangle + 1 noise audio, 4 gamepads, built-in rollback netplay, supported languages, linear-memory growth bug) and Firefly Zero origin (`Gamgee` Rust + `wasmi` on 196 KB RAM Adafruit PyBadge `180x148` TFT, Mar 2024 Firefly Zero start) are verified from `github.com/aduros/wasm4`, `r/WebAssembly`, and `blog.fireflyzero.com`.

## Primary Citations

- [GitHub — `aduros/wasm4`: Hardware Specs, Language Support & Automatic Rollback Netplay](https://github.com/aduros/wasm4)
- [Firefly Zero Blog — Bringing WebAssembly to Microcontrollers (`Gamgee`, `wasmi`, PyBadge -> Firefly Zero)](https://blog.fireflyzero.com/pages/history2/)
- [itch.io — WASM-4 Game Jam & Hardware Contract](https://itch.io/jam/wasm4)
