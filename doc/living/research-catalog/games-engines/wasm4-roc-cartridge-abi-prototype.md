---
slug: wasm4-roc-cartridge-abi-prototype
title: "Designing a WASM-4-Inspired Pure Roc Cartridge ABI for ROC Arcade (#28437)"
category: games-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - wasm4-and-firefly-zero-wasm-fantasy-consoles-2026.md
---

# Designing a `WASM-4`-Inspired Pure Roc Cartridge ABI for ROC Arcade (`#28437`)

## Starter Summary

Translates [WASM-4 & Firefly Zero's fixed-memory WebAssembly cartridge model](wasm4-and-firefly-zero-wasm-fantasy-consoles-2026.md) into a minimal host ABI for `#28437` ROC Arcade games—enabling instant browser/desktop/Android portability and automatic host-level rollback snapshots.

## Key Questions for `r2` Promotion

1. **Roc Pure State Serialization**: Specify a zero-allocation fixed-slab framebuffer + input-bitmask ABI between a Rust/`wasmi`/browser host and a Roc `.wasm` cartridge.
2. **Rollback Determinism Check**: Define a BLAKE3 frame-hash CI test proving identical 60 Hz state across native and Wasm hosts.

## Primary Citations

- [GitHub — `aduros/wasm4` Hardware Specs](https://github.com/aduros/wasm4)
