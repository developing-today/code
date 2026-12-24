---
slug: wasm-4-and-firefly-zero-cartridge-abi-lessons-for-roc-arcade
title: "Extracting WASM-4 & Firefly Zero Cartridge ABI Lessons for ROC Arcade (#28437)"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md
---

# Extracting `WASM-4` & `Firefly Zero` Cartridge ABI Lessons for `ROC Arcade` (`#28437`)

## Starter Summary

Applies [`WASM-4` (`64 KB` RAM, zero-glue Wasm ABI, automatic rollback) and `Firefly Zero` (`Wasmi` handheld parity)](wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md) to define `ROC Arcade`'s cartridge memory & host-call specification.

## Key Questions for `r2` Promotion

1. **Linear-Memory Snapshot Budget**: Pick a fixed cartridge state cap (`256 KB`–`1 MB`) that keeps rollback saves under `0.2 ms` while fitting compiled Roc apps.
2. **Pure Host-Call Surface**: Decide between memory-mapped framebuffer (`WASM-4`) vs. typed draw-command ring buffer (`Firefly Zero` / `ROC Arcade`).

## Primary Citations

- [GitHub — `aduros/wasm4`](https://github.com/aduros/wasm4)
