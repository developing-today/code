---
slug: picotron-030-fantasy-workstation-pfx6416-pod-and-8mips-contract-2026
title: "Picotron 0.3.0 (Beta Mar 2026): Fantasy Workstation Architecture, 8 MIPS Lua 5.4 VM, PFX6416 Synth & POD Sandboxing"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - roc-arcade-picotron-style-instruction-budget-and-pod-saves.md
  - wasm-4-fantasy-console-64kb-cartridge-and-automatic-rollback-netplay-2026.md
---

# `Picotron 0.3.0` (Beta Mar 2026): Fantasy Workstation Architecture, `8 MIPS` Lua 5.4 VM, `PFX6416` Synth & `POD` Sandboxing

## Summary

Lexaloffle's **`Picotron`** (`v0.3.0` Beta Mar 14, 2026 / `v0.3.0d2`, `$19.99`, proprietary) expands the `PICO-8` fantasy-console idea into a 16-bit-inspired **Fantasy Workstation**: a `480x270` 64-color display, a **`PFX6416`** 64-node/16-channel synth, **`POD`** object-data serialization, **`Anywhen`** automatic file versioning, and an **`8M` Lua 5.4 VM instructions/sec** virtual CPU cap split across isolated per-process VMs—making cartridges run at consistent speed from high-end desktops down to old web netbooks.

## Architecture & Evolution

- **Hardware & Runtime Contract (`0.3.0d2`, 2026)**:
  - **Display & Graphics**: `480x270`, `240x135`, or `160x90` with `64` definable colors, `8x8` fill patterns, blend tables, stencil bits, and `tline3d` perspective-correct texture rasterization.
  - **Audio (`PFX6416`)**: 64-node, 16-channel realtime synthesizer (wavetable, FM/ring mod, delay, resonant HP/LP filters, wave-shaping) + 8-channel tracker; complete custom-instrument songs fit in **`5–20 KB`**.
  - **CPU & Memory**: `8 MIPS` (`8M` Lua 5.4 VM instructions/sec) divided across per-process VMs; `16 MB` runtime RAM; **`<= 256 KB`** compressed `.p64.png` BBS cartridges, git-friendly `.p64` folder-cartridges, **`8 MB`** HTML export cap, and **`32 MB`** binary export cap (plus `fetch()` for extra data).
  - **Self-Hosted Userland**: Code, sprite, map, and music editors are themselves userland Picotron Lua apps (JIT-reloaded live) running inside a sandboxed virtual filesystem with **`POD`** (Picotron Object Data) table serialization and **`Anywhen`** versioning.
  - **Headless Mode**: `picotron -x foo.lua` executes a single userland process headless inside the virtual drive.

## Design Trade-Offs & Failure Modes

- **Broken `PICO-8` Cart Compatibility**: Because `Picotron` relies on **64-bit IEEE floating point** (making it **64-bit-host only** as of 2026) rather than `PICO-8`'s fixed-point math, `PICO-8` carts require porting instead of running unmodified.
- **Scope Creep Warning**: Lexaloffle explicitly warns that calling Picotron a "Workstation" is "both a promise and a warning"—removing PICO-8's tight constraints invites developers to get lost building huge projects.

## Cross-Platform, Wasm & Android Implications

- Runs on 64-bit Windows, macOS, Linux, Raspberry Pi, and HTML5/Web (with `Splore` BBS browsing added in `0.2.2`, Jan 2026); exported carts are license-restricted from loading arbitrary third-party carts to prevent unauthorized runtime redistribution.

## Concrete Relevance to `developing-today/code`

- **`#28437` ROC Arcade**: Evaluate **[`Picotron`-style instruction budgets & `POD`-style save bundles](roc-arcade-picotron-style-instruction-budget-and-pod-saves.md)** alongside `WASM-4`'s `64 KB` snapshot discipline so `#28437` cartridges stay cozy, deterministic, and cross-platform.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Picotron` release timeline (Alpha Mar 14, 2024; `Splore` in `0.2.2` Jan 2026; `v0.3.0` Beta Mar 14, 2026; `v0.3.0d2`), specs (`480x270`/`240x135`/`160x90`, 64 colors, `tline3d`, `PFX6416` 64-node/16-ch synth + 8-ch tracker, `5–20 KB` music, `8M` Lua 5.4 VM insts/sec, `256 KB` `.p64.png`, `8 MB` HTML / `32 MB` binary export, `POD`, `Anywhen`, `picotron -x`), and 64-bit float incompatibility with PICO-8 fixed-point are verified from `lexaloffle.com` and Wikipedia.

## Primary Citations

- [Lexaloffle — `Picotron` Official Specifications & Features (`v0.3.0d2`)](https://www.lexaloffle.com/picotron.php)
- [Lexaloffle — `Picotron` User Manual (`POD`, `Anywhen`, Export Caps & Headless Mode)](https://www.lexaloffle.com/dl/docs/picotron_manual.html)
- [Lexaloffle — `Picotron` FAQ (`PICO-8` Compatibility & Cartridge Licensing)](https://www.lexaloffle.com/picotron.php?page=faq)
- [Wikipedia — `Picotron` (`v0.3.0` Beta Mar 14, 2026 & History)](https://en.wikipedia.org/wiki/Picotron)
