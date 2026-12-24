---
slug: roc-arcade-wasm-cartridge-constraints
title: "ROC Arcade Cartridge Constraints: Comparing WASM-4 (64 KB) vs. Roc Pure-Functional Host ABI"
category: games-platforms
lane: games-and-engines
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - fantasy-consoles-wasm4-pico8-tic80-firefly-zero-2026.md
---

# ROC Arcade Cartridge Constraints: Comparing WASM-4 (`64 KB`) vs. Roc Pure-Functional Host ABI

## Starter Summary

Translating [WASM-4 and Firefly Zero's](fantasy-consoles-wasm4-pico8-tic80-firefly-zero-2026.md) constrained `.wasm` cartridge model into **ROC Arcade Catalog (`#28437`)** requires choosing explicit memory, fixed-tick, draw-list, audio, and save-state budgets tailored to Roc's pure-functional value semantics and reference-counted allocations.

## Key Questions for `r2` Promotion

1. **Draw-List vs. Raw Framebuffer**: Compare a WASM-4-style 2bpp raw framebuffer against a compact tagged draw-command buffer for Roc pure `step : State, Input -> (State, List DrawCmd)`.
2. **Deterministic Replay & Netplay**: Specify canonical fixed-point input logs for rollback netplay and automated CI golden-frame regression tests.

## Primary Citations

- [Firefly Zero — A Brief History of Fantasy Video Game Consoles](https://blog.fireflyzero.com/pages/history1/)
