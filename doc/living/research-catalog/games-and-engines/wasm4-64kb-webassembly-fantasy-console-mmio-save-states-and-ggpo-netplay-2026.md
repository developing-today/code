---
slug: wasm4-64kb-webassembly-fantasy-console-mmio-save-states-and-ggpo-netplay-2026
title: "WASM-4: 64 KB Linear-RAM WebAssembly Fantasy Console with Memory-Mapped I/O, Save States & Automatic GGPO Netplay"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - wasm4-64kb-linear-memory-snapshot-pattern-for-roc-arcade.md
  - ggrs-and-matchbox-rust-wasm-deterministic-rollback-netcode-over-webrtc-2026.md
---

# `WASM-4`: `64 KB` Linear-RAM WebAssembly Fantasy Console with Memory-Mapped I/O, Save States & Automatic GGPO Netplay

## Summary

**`WASM-4`** (`wasm4.org`, `aduros/wasm4`) is a minimalist, language-agnostic WebAssembly fantasy console whose entire virtual machine fits inside a **single `64 KB` linear-memory page**: `160x160` 4-color `60 Hz` display, `64 KB` `.wasm` cartridge cap, `1024`-byte persistent disk, 4-channel retro synth (`2` pulse, `1` triangle, `1` noise), zero JS/HTML glue, a tiny native C runtime (even microcontrollers), and **automatic GGPO-style rollback netplay** for every local-multiplayer cartridge.

## Architecture & Evolution

- **Hardware Contract**:
  - **Display**: `160x160` pixels, 4 customizable palette colors, `60 Hz` fixed refresh.
  - **Memory & I/O**: `64 KB` linear RAM with **memory-mapped I/O** (framebuffer, palette, gamepad state, mouse) + `1024`-byte persistent storage.
  - **Cartridges**: Self-contained `.wasm` files capped at `64 KB`, compiled from AssemblyScript, C/C++, D, Go, Nelua, Nim, Odin, Rust, WAT, or Zig—with zero host JS/HTML boilerplate.
  - **Audio**: 2 pulse channels, 1 triangle channel, 1 noise channel.
- **Why Automatic Rollback Netplay Works Effortlessly**:
  - Because the entire console state—game variables, stack, framebuffer, and MMIO—lives inside a deterministic `64 KB` linear memory buffer, the host can `memcpy` save states every frame in microseconds and drive **GGPO-style rollback netcode** transparently for any local-multiplayer cart!

## Design Trade-Offs & Failure Modes

- **Extreme `64 KB` Ceiling**: Great for game-jam discipline and instant snapshots, but restrictive for higher-resolution sprites, richer palettes, or languages with larger Wasm runtimes unless carefully stripped.
- **Low-Level MMIO**: Raw memory-mapped framebuffer programming is fun for systems hackers, whereas `#28437` ROC Arcade benefits from pure, typed Roc host commands while preserving WASM-4's tiny, snapshottable state contract.

## Cross-Platform, Wasm & Android Implications

- Runs identically in desktop/mobile browsers and via its lightweight native C runtime (no WebViews!) on Linux, Windows, macOS, handhelds, and low-powered microcontrollers.

## Concrete Relevance to `developing-today/code`

- **`#28437` ROC Arcade Architecture**: Apply **[`WASM-4`'s `64 KB` linear-memory snapshot pattern to `#28437` ROC Arcade](wasm4-64kb-linear-memory-snapshot-pattern-for-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `WASM-4` specs (`160x160`, 4 colors, `60 Hz`, `64 KB` linear RAM, `64 KB` `.wasm` cap, `1024`-byte disk, 4-channel audio, MMIO, save states, supported languages, lightweight C native runtime, and GGPO-based automatic netplay) are verified from `wasm4.org`, `wasm4.org/docs/`, and `github.com/aduros/wasm4`.

## Primary Citations

- [`WASM-4` Official Homepage (GGPO Netplay & Native C Runtime)](https://wasm4.org/)
- [`WASM-4` Official Docs — Hardware Specifications (`160x160`, `64 KB` RAM/ROM, MMIO)](https://wasm4.org/docs/)
- [GitHub — `aduros/wasm4` (Supported Languages & Architecture)](https://github.com/aduros/wasm4)
