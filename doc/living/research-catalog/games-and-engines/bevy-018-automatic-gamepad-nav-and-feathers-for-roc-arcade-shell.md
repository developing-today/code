---
slug: bevy-018-automatic-gamepad-nav-and-feathers-for-roc-arcade-shell
title: "Evaluating Bevy 0.18 Automatic 8-Way Gamepad Navigation & Feathers Widgets for the ROC Arcade Shell"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - bevy-017-and-018-sep-2025-to-jan-2026-solari-raytracing-feathers-headless-ui-subsecond-hotpatching-and-automatic-gamepad-nav-2026.md
---

# Evaluating `Bevy 0.18` Automatic 8-Way Gamepad Navigation & `Feathers` Widgets for the `ROC Arcade` Shell

## Starter Summary

Evaluates [`Bevy 0.18`'s Automatic 8-Way Directional Navigation, `Feathers` widgets, and `wgpu` WebGPU export](bevy-017-and-018-sep-2025-to-jan-2026-solari-raytracing-feathers-headless-ui-subsecond-hotpatching-and-automatic-gamepad-nav-2026.md) for the `ROC Arcade` (`#28437`) cabinet/browser launcher UI.

## Key Questions for `r2` Promotion

1. **Cabinet UX**: Test 8-way gamepad navigation across a 50-cartridge `ROC Arcade` grid with zero custom focus wiring.
2. **WebGPU Footprint**: Measure `Bevy 0.18` Wasm bundle size with minimal Cargo Feature Collections vs. `SDL3` + `egui`.

## Primary Citations

- [Bevy Engine — `Bevy 0.18` Release Notes](https://bevy.org/news/bevy-0-18/)
