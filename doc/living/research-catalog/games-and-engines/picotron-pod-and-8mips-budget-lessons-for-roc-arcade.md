---
slug: picotron-pod-and-8mips-budget-lessons-for-roc-arcade
title: "Extracting Picotron's POD Serialization, 8 MIPS Budget Fairness & PFX6416 Audio Lessons for ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md
---

# Extracting `Picotron`'s `POD` Serialization, `8 MIPS` Budget Fairness & `PFX6416` Audio Lessons for `ROC Arcade`

## Starter Summary

Applies [`Picotron 0.3` Beta's `8 MIPS` per-process VM budget, `POD` typed data store, `PFX6416` procedural synth, and `256 KB` `.p64.png` cartridge packaging](picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md) to `ROC Arcade` (`#28437`).

## Key Questions for `r2` Promotion

1. **Wasm Fuel Budgeting**: Map `Picotron`'s `8 MIPS` fairness model onto `Wasmtime`/`Wasmi` per-frame fuel caps.
2. **Shareable PNG Cartridges**: Prototype a `ROC Arcade` cartridge card format (`.roc.png` with embedded `BLAKE3` manifest).

## Primary Citations

- [Lexaloffle — `Picotron` Official Specifications](https://www.lexaloffle.com/picotron.php)
