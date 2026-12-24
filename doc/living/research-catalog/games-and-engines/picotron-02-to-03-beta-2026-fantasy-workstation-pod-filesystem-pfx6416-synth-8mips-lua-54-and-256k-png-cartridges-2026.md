---
slug: picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026
title: "Picotron 0.2–0.3 Beta (v0.3.0e, Mar 2026): Lexaloffle's 16-Bit Fantasy Workstation, POD Filesystem, PFX6416 64-Node Synth, 8 MIPS Lua 5.4 Sandbox, Splore & podnet://"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - picotron-pod-and-8mips-budget-lessons-for-roc-arcade.md
  - wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md
---

# `Picotron` `0.2`–`0.3` Beta (`v0.3.0e`, Mar 2026): Lexaloffle's 16-Bit Fantasy Workstation, `POD` Filesystem, `PFX6416` 64-Node Synth, `8 MIPS` Lua 5.4 Sandbox, `Splore` & `podnet://`

## Summary

Graduating from Alpha (Mar 14, 2024) to **Beta (`v0.3.0` on March 14, 2026 -> `v0.3.0e`)**, Lexaloffle's **`Picotron`** ($19.99; Windows, macOS, Linux, Raspberry Pi 64-bit, plus `.wasm` HTML exporter) extends the `PICO-8` fantasy-console ethos into a **16-bit Fantasy Workstation**: a `480x270` 64-color display (`tline3d` perspective-correct rasterizer, `240x135`/`160x90`/`320x180`/`240x180` modes), **`16 MB` RAM**, a deterministic **`8 MIPS`** per-process Lua 5.4 VM budget, the **`PFX6416`** 64-node/16-channel synthesizer (`5–20 KB` music on disk), **`POD` (Picotron Object Data)** virtual filesystem, git-friendly `.p64` + **`256 KB` `.p64.png`** shareable cartridges, **`Splore`** BBS (`0.2.2`, Jan 2026), and **`0.3`**'s `podnet://` cloud storage, WebSockets, and BBS highscores.

## Architecture & Evolution

- **Self-Hosting Fantasy OS**: Every built-in editor (code, sprites, tilemaps, synth designer, 8-channel tracker, terminal, file browser) is itself a userland Lua cartridge using `/system/lib` and editable live inside Picotron.
- **Deterministic Performance Envelope (`8 MIPS`)**: Each process runs in an isolated Lua 5.4 VM sharing a hard **`8M` VM instructions/second** ceiling—so cartridges authored on high-end desktops behave consistently on low-end netbooks and Wasm browsers.
- **Ultra-Compact Media & Packaging**:
  - **`PFX6416`**: 64-node, 16-channel realtime synth (wavetable, FM/ring mod, resonant HP/LP filters, wave-shaping; `0.3` adds PCM & SFX instruments) keeping full soundtracks to `5–20 KB`.
  - **Cartridge Formats**: `.p64` (git-friendly plain text), `.p64.rom` (binary), and `.p64.png` (max `256 KB` ROM steganographically embedded in a shareable PNG!).

## Design Trade-Offs & Failure Modes

- **64-Bit-Only & Non-`PICO-8` Cart Compatibility**: Unlike `PICO-8`, `Picotron` requires 64-bit hosts (heavy reliance on 64-bit floats) and cannot run `PICO-8` cartridges directly due to VM/floating-point differences.
- **Proprietary Runtime Licensing**: Commercial closed-source runtime ($19.99); open-source runtime source export (`export foo.src`) is deferred to `Picotron 1.0` with licensing TBD.

## Cross-Platform, Wasm & Android Implications

- Ships native 64-bit Windows/macOS/Linux/Raspi binaries and a `.wasm` HTML exporter (`0.3` adds custom HTML templates & touch controls for mobile browsers).

## Concrete Relevance to `developing-today/code`

- **`ROC Arcade` (`#28437`) Design Lessons**: Extract **[`Picotron`'s `POD` serialization, `8 MIPS` instruction-budget fairness, and `PFX6416` procedural audio lessons for `ROC Arcade`](picotron-pod-and-8mips-budget-lessons-for-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Picotron 0.3.0` Beta (Mar 14, 2026; `v0.3.0e`), `480x270` 64-color display (`tline3d`), `16 MB` RAM, `8 MIPS` per-process Lua 5.4 VM cap, `PFX6416` 64-node/16-channel synth (`5–20 KB` music), `POD` filesystem, `.p64` / `256 KB` `.p64.png` cartridges, `Splore` (`0.2.2`, Jan 2026), `podnet://`/WebSockets/BBS highscores (`0.3`), and 64-bit-only requirement are verified directly from `lexaloffle.com/picotron.php`, `picotron.php?page=roadmap`, and Wikipedia.

## Primary Citations

- [Lexaloffle — `Picotron` Official Specifications (`v0.3.0e`, `PFX6416`, `POD`, `8 MIPS`, `256K` `.p64.png`)](https://www.lexaloffle.com/picotron.php)
- [Lexaloffle — `Picotron` Roadmap (`0.2.2` `Splore`, `0.3` Beta `podnet://` & WebSockets, `1.0` Plan)](https://www.lexaloffle.com/picotron.php?page=roadmap)
- [Wikipedia — `Picotron` History, `16 MB` RAM & 64-Bit-Only Architecture](https://en.wikipedia.org/wiki/Picotron)
