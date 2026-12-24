---
slug: wasm4-fantasy-console-160x160-4-color-wasm32-cartridge-abi-for-roc-arcade-2026
title: "WASM-4 Fantasy Console (aduros/wasm4): 160x160 4-Color 60 Hz Memory-Mapped wasm32 Cartridge ABI as a Blueprint for ROC Arcade (#28437)"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - roc-arcade-wasm4-inspired-memory-mapped-cartridge-abi.md
---

# `WASM-4` Fantasy Console (`aduros/wasm4`): `160x160` 4-Color `60 Hz` Memory-Mapped `wasm32` Cartridge ABI as a Blueprint for `ROC Arcade` (`#28437`)

## Summary

**`WASM-4`** (`github.com/aduros/wasm4`) is an open-source WebAssembly fantasy console that constrains every game cartridge to a **`160x160` pixel, 4-customizable-color, `60 Hz`** display driven through a tiny, memory-mapped **`wasm32`** ABI. Because the hardware contract is pure WebAssembly linear memory + a handful of host imports, cartridges written in **any** language that compiles to `wasm32` (Roc, Rust, Zig, C, AssemblyScript) run identically on any host—making `WASM-4` the clearest architectural reference for **ROC Arcade Catalog (`#28437`)**.

## Architecture & Evolution

- **Strict Hardware Constraints as a Design Multiplier**:
  - Fixed **`160x160`**, **4-color palette**, **`60 Hz`** tick eliminates resolution/DPI fragmentation, shader churn, and asset-pipeline bloat.
  - Because the entire cartridge state lives inside a bounded `wasm32` linear memory region, **save states, instant rewind, deterministic replay, and `GGRS` rollback snapshots** become trivial byte-slice copies!
- **Language-Agnostic `wasm32` ABI**:
  - Cartridges export `start()` and `update()` and communicate with the host via fixed memory-mapped registers (palette, gamepad state, framebuffer) plus minimal drawing/tone/disk imports—decoupling game logic completely from host rendering (`Canvas2D`, `wgpu`, SDL, or Android SurfaceView).

## Design Trade-Offs & Failure Modes

- **4-Color / `160x160` Aesthetic Ceiling**: Ideal for Game Boy-era retro arcade titles, but too restrictive for 16-bit/SNES-era or high-res vector games unless ROC Arcade defines an optional higher-tier profile (e.g., `320x180` 16-color/RGB565) with the same memory-mapped ABI discipline.
- **No Built-In Physics or Scene Graph**: Keeps cartridges tiny (`<64 KB`), but requires a shared pure-Roc arcade helper package for tile collision, fixed-point math, and sprite sheets.

## Cross-Platform, Wasm & Android Implications

- A single `.wasm` cartridge runs zero-install in browsers, native desktop shells, and Android WebView/Wasmtime hosts with identical deterministic frame behavior.

## Concrete Relevance to `developing-today/code`

- **ROC Arcade (`#28437`) Cartridge Contract**: Draft **[a `WASM-4`-inspired memory-mapped `wasm32` cartridge ABI for `doc/roc-arcade-program/`](roc-arcade-wasm4-inspired-memory-mapped-cartridge-abi.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `WASM-4` (`aduros/wasm4`) WebAssembly fantasy console specifications (`160x160` pixels, 4 customizable colors, `60 Hz` update rate, language-agnostic `wasm32` cartridge execution across devices) are verified from `github.com/aduros/wasm4` and `saashub.com`.

## Primary Citations

- [GitHub — `aduros/wasm4` (Build Retro Games Using WebAssembly for a Fantasy Console)](https://github.com/aduros/wasm4)
- [SaaSHub — `WASM-4` Fantasy Console Overview (`160x160`, 4 Colors, WebAssembly Portability)](https://www.saashub.com/compare-defold-engine-vs-wasm-4)
