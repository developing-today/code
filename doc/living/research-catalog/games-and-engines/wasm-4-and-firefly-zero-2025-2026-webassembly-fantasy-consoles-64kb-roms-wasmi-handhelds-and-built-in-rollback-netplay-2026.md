---
slug: wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026
title: "WASM-4 & Firefly Zero (2024–2026): WebAssembly Fantasy Consoles, 64 KB Language-Agnostic .wasm Cartridges, Wasmi Microcontroller Runtimes & Built-In Rollback Netplay"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - wasm-4-and-firefly-zero-cartridge-abi-lessons-for-roc-arcade.md
  - ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md
---

# `WASM-4` & `Firefly Zero` (2024–2026): WebAssembly Fantasy Consoles, `64 KB` Language-Agnostic `.wasm` Cartridges, `Wasmi` Microcontroller Runtimes & Built-In Rollback Netplay

## Summary

**`WASM-4`** and **`Firefly Zero`** prove that **WebAssembly (`.wasm`) is the ideal universal cartridge format for modern fantasy consoles**: `WASM-4` pairs a strict `160x160` 4-color `64 KB` linear-RAM / `64 KB` `.wasm` cartridge spec with **zero JS/HTML glue** and **automatic rollback netplay for every local multiplayer game**, while `Firefly Zero` extends the same philosophy onto **real GBA-sized (`240x160`) handheld hardware** running a Rust + **`Wasmi`** runtime (proven down to `196 KB` RAM microcontrollers!) with Bluetooth same-room multiplayer and bit-identical desktop emulator parity.

## Architecture & Evolution

- **`WASM-4` (`aduros/wasm4`)**:
  - **Fixed Hardware Spec**: `160x160` 4-color `60 Hz` display, `64 KB` linear RAM with memory-mapped I/O & instant save states, `64 KB` cartridge limit, 4-channel synth (2 pulse, 1 triangle, 1 noise), `1024`-byte persistent disk, up to 4 gamepads + keyboard/mouse/touch.
  - **Language-Agnostic Zero-Glue ABI**: Supports Rust, Zig, Go, C/C++, Odin, Nim, AssemblyScript, D, Nelua, and WAT out of the box, plus a tiny C runtime for native/microcontroller execution.
  - **Zero-Effort Netplay**: Because the entire machine state fits inside `64 KB` linear RAM, `WASM-4` automatically grants **rollback netplay** to any local multiplayer cartridge by syncing only controller inputs!
- **`Firefly Zero` (`fireflyzero.com`, 2024–2026)**:
  - Born from proving `WASM-4` games could run on an Adafruit PyBadge (`196 KB` RAM) via **Rust + `Wasmi`** (`Gamgee` prototype).
  - Ships a GBA-resolution (`240x160`) Wasm handheld with a touchpad, Bluetooth same-room multiplayer, CLI workflow (`firefly_cli new/build`, `firefly_cli catalog list`), and identical runtime execution between `firefly_emulator` and physical hardware.

## Design Trade-Offs & Failure Modes

- **Strict Memory/Cartridge Caps vs. High-Level Runtimes**: `64 KB` `.wasm` caps favor Rust, Zig, C, and TinyGo; garbage-collected or heavy-runtime languages need careful dead-code stripping or a slightly larger `ROC Arcade` budget (`256 KB`–`1 MB`) to comfortably host compiled Roc cartridges.

## Cross-Platform, Wasm & Android Implications

- Sandboxed, deterministic `.wasm` cartridges run identically in browsers, desktop hosts, Android apps, and embedded Rust (`Wasmi`) handhelds without recompiling per OS.

## Concrete Relevance to `developing-today/code`

- **Cartridge ABI Blueprint**: Extract **[`WASM-4` & `Firefly Zero` memory-mapped / host-call cartridge ABI lessons for `ROC Arcade` (`#28437`)](wasm-4-and-firefly-zero-cartridge-abi-lessons-for-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `WASM-4` hardware specs (`160x160`, 4 colors, `60 Hz`, `64 KB` RAM / `64 KB` cart, `1024` B disk, 4-channel audio, automatic rollback netplay, 10 languages) and `Firefly Zero` architecture (`240x160`, Rust + `Wasmi` proven on `196 KB` RAM PyBadge, Bluetooth same-room multiplayer, `firefly_cli`/`firefly_emulator`) are verified directly from `github.com/aduros/wasm4` and `blog.fireflyzero.com`.

## Primary Citations

- [GitHub — `aduros/wasm4`: WebAssembly Fantasy Console Specs & Built-In Rollback Netplay](https://github.com/aduros/wasm4)
- [Firefly Zero Blog — Bringing WebAssembly to Microcontrollers (`Rust` + `Wasmi` on `196 KB` PyBadge)](https://blog.fireflyzero.com/pages/history2/)
- [Firefly Zero Blog — Call for Games (`240x160` Handheld, Bluetooth Multiplayer & `firefly_cli`)](https://blog.fireflyzero.com/pages/call-for-games/)
