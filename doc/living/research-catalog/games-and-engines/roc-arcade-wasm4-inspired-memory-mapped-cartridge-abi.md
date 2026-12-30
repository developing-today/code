---
slug: roc-arcade-wasm4-inspired-memory-mapped-cartridge-abi
title: "Designing a WASM-4-Inspired Memory-Mapped wasm32 Cartridge ABI for ROC Arcade (#28437)"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - wasm4-fantasy-console-160x160-4-color-wasm32-cartridge-abi-for-roc-arcade-2026.md
---

# Designing a `WASM-4`-Inspired Memory-Mapped `wasm32` Cartridge ABI for `ROC Arcade` (`#28437`)

## Starter Summary

Adapts [`WASM-4`'s `160x160` `60 Hz` memory-mapped `wasm32` cartridge contract](wasm4-fantasy-console-160x160-4-color-wasm32-cartridge-abi-for-roc-arcade-2026.md) into a versioned `ROC Arcade` platform ABI supporting deterministic byte-slice snapshots, rewind, and multi-host execution.

## Key Questions for `r2` Promotion

1. **Resolution & Palette Tiers**: Decide whether `ROC Arcade` standardizes on `160x160` (4-color) or `320x180` (16-color/indexed) for `doc/roc-arcade-program/`.
2. **Roc Platform Host Boundary**: Map Roc's pure `Model -> Input -> (Model, FrameCmds)` loop onto a zero-copy `wasm32` linear-memory buffer.

## Primary Citations

- [GitHub — `aduros/wasm4`](https://github.com/aduros/wasm4)
