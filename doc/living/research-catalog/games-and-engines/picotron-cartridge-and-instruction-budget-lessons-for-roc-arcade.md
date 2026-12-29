---
slug: picotron-cartridge-and-instruction-budget-lessons-for-roc-arcade
title: "Applying Picotron Cartridge (.p64.png), POD & Deterministic Instruction-Budget Lessons to #28437 ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - picotron-beta-03-fantasy-workstation-480x270-pfx6416-pod-and-headless-cli-2026.md
---

# Applying `Picotron` Cartridge (`.p64.png`), `POD` & Deterministic Instruction-Budget Lessons to `#28437` ROC Arcade

## Starter Summary

Adapts [`Picotron`'s dual text/PNG cartridge packaging, `8M` inst/sec pacing budget, sandboxed BBS execution, and `-x` headless test mode](picotron-beta-03-fantasy-workstation-480x270-pfx6416-pod-and-headless-cli-2026.md) to `#28437` ROC Arcade.

## Key Questions for `r2` Promotion

1. **Wasm Fuel Metering**: Mirror `Picotron`'s `8M` inst/sec budget using Wasmtime/host fuel limits so carts never hang the launcher.
2. **PNG Cartridge Steganography**: Evaluate embedding a compact `.roc`/`.wasm` cart inside a shareable cartridge-art PNG.

## Primary Citations

- [Lexaloffle — `Picotron` Official Page](https://www.lexaloffle.com/picotron.php)
