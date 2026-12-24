---
slug: wasm4-64kb-linear-memory-snapshot-pattern-for-roc-arcade
title: "Applying WASM-4 64 KB Linear-Memory Snapshot Patterns to #28437 ROC Arcade Save States & Replays"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - wasm4-64kb-webassembly-fantasy-console-mmio-save-states-and-ggpo-netplay-2026.md
---

# Applying `WASM-4` `64 KB` Linear-Memory Snapshot Patterns to `#28437` ROC Arcade Save States & Replays

## Starter Summary

Adapts [`WASM-4`'s compact linear-memory snapshot contract](wasm4-64kb-webassembly-fantasy-console-mmio-save-states-and-ggpo-netplay-2026.md) to `#28437` ROC Arcade for instant save states, rewind debugging, and deterministic replays.

## Key Questions for `r2` Promotion

1. **State Budget**: Define a bounded per-cartridge state ceiling (e.g., `64 KB`–`256 KB`) for O(1) ring-buffer rollback snapshots.
2. **Input Replay Log**: Pair initial state seed + per-frame input bitmask for tiny shareable replays.

## Primary Citations

- [`WASM-4` Official Docs](https://wasm4.org/docs/)
