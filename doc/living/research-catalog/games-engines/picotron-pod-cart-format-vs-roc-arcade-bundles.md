---
slug: picotron-pod-cart-format-vs-roc-arcade-bundles
title: "Comparing Picotron .p64/.p64.png & POD Cartridges with ROC Arcade (#28437) Bundle Specs"
category: games-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - pico8-vs-picotron-fantasy-workstation-v03-2026.md
---

# Comparing `Picotron` `.p64`/`.p64.png` & `POD` Cartridges with ROC Arcade (`#28437`) Bundle Specs

## Starter Summary

Distills [Picotron `v0.3.0`'s dual cartridge packaging (`.p64` git-friendly text + `256 KB` `.p64.png` shareable ROMs) and `PFX6416` 5–20 KB audio budgets](pico8-vs-picotron-fantasy-workstation-v03-2026.md) into concrete packaging constraints for `#28437` ROC Arcade games.

## Key Questions for `r2` Promotion

1. **Git-Friendly Source vs. Single-File Shareable Cart**: Design a BLAKE3-verified ROC Arcade bundle (e.g., `.wasm` + manifest/cover art) that stays under 256 KB for instant browser cold-start.
2. **Procedural Synth Budget**: Compare compact FM/wavetable synth patches against Opus/Vorbis loops for arcade audio size budgets.

## Primary Citations

- [Lexaloffle — `Picotron` Official Specifications](https://www.lexaloffle.com/picotron.php)
