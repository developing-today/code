---
title: "Firefly Zero Zig SDK & Wasm Cartridge Host ABI for ROC Arcade (Starter)"
lane: "games-and-engines"
batch: "lane1-b062"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
---

# Firefly Zero Zig SDK & Wasm Cartridge Host ABI for ROC Arcade (Starter)

> **Status**: `r1` starter draft seeded from [Firefly Zero Multi-Language Wasm Cartridge ABI & Zig/Rust SDKs (2026)](./firefly-zero-zig-sdk-and-multi-language-wasm-cartridge-abi-2026.md).

## Goal
Evaluate adopting four Firefly Zero runtime primitives into the ROC Arcade cartridge specification ([WASM-4-Inspired Memory-Mapped Cartridge ABI](./roc-arcade-wasm4-inspired-memory-mapped-cartridge-abi.md)):
1. **Per-callback WebAssembly fuel limits** to prevent infinite-loop hangs.
2. **Declarative manifest (`stack_size` default 16 KiB, `cheats` callback table, SHA-256 verified `[files]` auto-conversion)**.
3. **Deterministic RNG seeding (`set_seed` / `get_random`)** for replay verification and automated testing.
4. **Live `cpu` (`lag`/`busy`/`idle`) and `memory` (`floor`) telemetry** in the desktop host overlay.

## Open Design Questions
- Benchmark `wasmi` vs. `wasmtime` fuel metering overhead on 60 FPS ROC Arcade test cartridges.
- Compare `firefly-zig`'s `build.zig` guest packaging ergonomics against Roc's Zig compiler rewrite Wasm output.
