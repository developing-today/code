---
slug: tic-80-cart-png-chunk-and-playdate-1bit-design-for-roc-arcade
title: "Applying TIC-80 caRt PNG Chunks & Playdate Zero-GPU Constraints to #28437 ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - tic-80-and-playdate-constrained-fantasy-and-handheld-arcade-contracts-2026.md
---

# Applying `TIC-80` `caRt` PNG Chunks & `Playdate` Zero-GPU Constraints to `#28437` ROC Arcade

## Starter Summary

Applies [`TIC-80`'s `caRt` PNG ancillary chunk format and `Playdate`'s zero-GPU / zero-GC-stall discipline](tic-80-and-playdate-constrained-fantasy-and-handheld-arcade-contracts-2026.md) to `#28437` ROC Arcade cartridge distribution and frame pacing.

## Key Questions for `r2` Promotion

1. **Shareable PNG Carts**: Define a custom PNG ancillary chunk (`rOcA`) for `#28437` cartridges that survives lossless viewers cleanly.
2. **Zero-GC Frame Pacing**: Verify Roc's opportunistic refcounting avoids `Playdate`-style Lua GC frame spikes.

## Primary Citations

- [GitHub — `nesbox/TIC-80`](https://github.com/nesbox/tic-80)
