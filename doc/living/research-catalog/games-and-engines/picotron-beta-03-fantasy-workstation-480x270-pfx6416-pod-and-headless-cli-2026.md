---
slug: picotron-beta-03-fantasy-workstation-480x270-pfx6416-pod-and-headless-cli-2026
title: "Picotron Beta (v0.3.0d2, Mar 14, 2026): Lexaloffle's 480x270 64-Color Fantasy Workstation, PFX6416 Synth, POD Filesystem & 8M Inst/s Lua 5.4 VM"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - picotron-cartridge-and-instruction-budget-lessons-for-roc-arcade.md
---

# `Picotron` Beta (`v0.3.0d2`, Mar 14, 2026): Lexaloffle's `480x270` 64-Color Fantasy Workstation, `PFX6416` Synth, `POD` Filesystem & `8M` Inst/s Lua 5.4 VM

## Summary

**`Picotron`** (Lexaloffle Games; Alpha Mar 14, 2024, **Beta Mar 14, 2026**, currently `v0.3.0d2`, `$19.99` proprietary) expands `PICO-8`'s minimalist philosophy into a 16-bit-era **Fantasy Workstation** with a **`480x270` 64-color display** (`tline3d`, stencil clipping, blend tables), **`PFX6416` 64-node / 16-channel synth**, **`POD` (Picotron Object Data)** virtual filesystem, **`8M` Lua 5.4 VM instructions/sec** deterministic CPU budget, Git-friendly `.p64` / `256 KB` `.p64.png` cartridges, sandboxed BBS cart execution, and **headless `picotron -x foo.lua`** CLI automation.

## Architecture & Evolution

- **Fantasy Hardware Contract**:
  - **Display**: `480x270` (or `240x135` / `160x90`), 64 definable colors, `8x8` fill patterns, palette swapping/blending, stencil bits, and `tline3d` for perspective-correct texture rasterization.
  - **Audio (`PFX6416`)**: 64-node, 16-channel realtime synth (wavetable, FM/ring mod, delay, HP/LP resonant filters, wave-shaping) storing full custom-instrument songs in **`5–20 KB`**.
  - **Deterministic Virtual CPU**: Separate modified Lua 5.4 VM per process sharing an **`8M` VM instructions/sec** budget—ensuring a cart that runs smoothly on a fast desktop behaves consistently on a low-powered netbook or web browser!
  - **Cartridges & `POD` Storage**: Every app/tool/game is a cartridge folder stored as a Git-friendly `.p64` text file or a shareable `256 KB` `.p64.png` ROM; `store()` serializes Lua tables directly as `POD` files.
- **Sandboxed BBS & Headless CLI**:
  - BBS carts run sandboxed directly without unsandboxing or consuming drive space (cached offline), while `picotron -x foo.lua` boots a single userland process headlessly and `picotron -home <dir>` isolates configs.

## Design Trade-Offs & Failure Modes

- **Proprietary Runtime**: Unlike open-source `WASM-4` or `#28437` ROC Arcade, `Picotron` is proprietary (`$19.99` license) and ties games to Lexaloffle's custom Lua 5.4 runtime.
- **Beta Flux**: Still in Beta (`v0.3.x`), with parts of the built-in file navigator still marked work-in-progress.

## Cross-Platform, Wasm & Android Implications

- Runs on Windows, macOS, Linux, Raspberry Pi, and exports standalone binaries and HTML/Web builds—its `8M` inst/sec VM pacing and `256 KB` PNG-cartridge distribution are gold-standard UX patterns for `#28437` ROC Arcade!

## Concrete Relevance to `developing-today/code`

- **`#28437` ROC Arcade Spec**: Extract **[`Picotron`'s cartridge, `POD`, and instruction-budget patterns for `#28437` ROC Arcade](picotron-cartridge-and-instruction-budget-lessons-for-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Picotron` Alpha (Mar 14, 2024) -> Beta (Mar 14, 2026), `v0.3.0d2`, `$19.99` proprietary license, `480x270` 64-color display (`tline3d`, stencil bits), `PFX6416` 64-node/16-channel synth (`5–20 KB` tracks), `8M` Lua 5.4 VM inst/sec budget, `.p64` / `256 KB` `.p64.png` carts, `POD` serialization, sandboxed BBS carts, and `picotron -x` / `-home` CLI flags are verified from `lexaloffle.com/picotron.php`, `lexaloffle.com/dl/docs/picotron_manual.html`, and Wikipedia.

## Primary Citations

- [Lexaloffle — `Picotron` Official Page (`v0.3.0d2` Specs & `PFX6416`)](https://www.lexaloffle.com/picotron.php)
- [Lexaloffle — `Picotron` User Manual (BBS Sandboxing & `-x` Headless CLI)](https://www.lexaloffle.com/dl/docs/picotron_manual.html)
- [Wikipedia — `Picotron` (Alpha Mar 2024 / Beta Mar 14, 2026)](https://en.wikipedia.org/wiki/Picotron)
