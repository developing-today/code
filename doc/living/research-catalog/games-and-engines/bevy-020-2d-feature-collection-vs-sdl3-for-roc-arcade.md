---
slug: bevy-020-2d-feature-collection-vs-sdl3-for-roc-arcade
title: "Evaluating Bevy 0.20 (2D Cargo Feature Collection + Gamepad UI Nav) vs. SDL3 for #28437 ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - bevy-016-to-020-gpu-driven-rendering-relationships-solari-and-gamepad-ui-2026.md
---

# Evaluating `Bevy 0.20` (`2D` Cargo Feature Collection + Gamepad UI Nav) vs. `SDL3` for `#28437` ROC Arcade

## Starter Summary

Compares [`Bevy 0.20` with `2D` Cargo feature collections and automatic 8-direction gamepad UI navigation](bevy-016-to-020-gpu-driven-rendering-relationships-solari-and-gamepad-ui-2026.md) against a minimal `SDL3` host shell for `#28437` ROC Arcade launcher/cabinet menus.

## Key Questions for `r2` Promotion

1. **Binary & Wasm Size**: Measure stripped Wasm + Linux binary size for `Bevy 0.20` `2D`+`UI` vs. `SDL3` `SDL_GPU`.
2. **Cabinet Menu Ergonomics**: Prototype `#28437` cartridge browser using Bevy's automatic directional gamepad navigation.

## Primary Citations

- [Bevy News — `Bevy 0.18` (`2D`/`UI` Feature Collections & Gamepad UI Nav)](https://bevy.org/news/bevy-0-18/)
