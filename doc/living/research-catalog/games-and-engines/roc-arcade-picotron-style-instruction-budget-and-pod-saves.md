---
slug: roc-arcade-picotron-style-instruction-budget-and-pod-saves
title: "Evaluating Picotron-Style Instruction Budgets & POD-Style Save Bundles for #28437 ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - picotron-030-fantasy-workstation-pfx6416-pod-and-8mips-contract-2026.md
---

# Evaluating `Picotron`-Style Instruction Budgets & `POD`-Style Save Bundles for `#28437` ROC Arcade

## Starter Summary

Applies [`Picotron 0.3.0`'s deterministic `8 MIPS` budget and `POD` save-table ergonomics](picotron-030-fantasy-workstation-pfx6416-pod-and-8mips-contract-2026.md) to `#28437` ROC Arcade cartridge limits and save-state packaging.

## Key Questions for `r2` Promotion

1. **Fuel/Instruction Metering**: Can Wasmtime fuel metering enforce a `Picotron`-style per-frame CPU cap so every cartridge runs identically on low-end mobile and desktop?
2. **Typed Save Format**: Compare Roc-serialized binary save pods against `WASM-4`'s raw `1024 B` disk buffer.

## Primary Citations

- [Lexaloffle — `Picotron` Specifications (`v0.3.0d2`)](https://www.lexaloffle.com/picotron.php)
