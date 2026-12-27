---
slug: bevy-020-2d-feature-collection-and-subsecond-hotpatch-for-roc-host
title: "Evaluating Bevy 0.20 2D Feature Collection & subsecond Hotpatching for #28437 ROC Arcade Tooling"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md
---

# Evaluating `Bevy 0.20` `2D` Feature Collection & `subsecond` Hotpatching for `#28437` ROC Arcade Tooling

## Starter Summary

Tests [`Bevy 0.18`–`0.20` `2D` Cargo Feature Collections, automatic 8-direction gamepad UI navigation, and `subsecond` Rust hotpatching](bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md) for `#28437` ROC Arcade launcher/editor shells.

## Key Questions for `r2` Promotion

1. **Compile & Wasm Size**: Measure `bevy` `2D`-only feature collection build time and Brotli Wasm size vs. thin `SDL3`/`wgpu`.
2. **Gamepad Menu Ergonomics**: Prototype an arcade launcher menu using `0.18`'s automatic directional navigation.

## Primary Citations

- [Bevy `0.18` Release Notes (Jan 13, 2026)](https://bevy.org/news/bevy-0-18/)
