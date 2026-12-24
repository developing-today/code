---
slug: playdate-rust-sdk-crank-input-1bit-dithering
title: "Playdate Rust SDK: 1-Bit Dithering & Crank Input Ergonomics"
category: games-platforms
lane: games-and-engines
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - picotron-playdate-constrained-fantasy-workstations-2026.md
---

# Playdate Rust SDK: 1-Bit Dithering & Crank Input Ergonomics

## Starter Summary

Explores building high-craft [Playdate](picotron-playdate-constrained-fantasy-workstations-2026.md) games in Rust (`no_std` ARM Cortex-M7), focusing on ordered Bayer/Atkinson 1-bit dithering and mapping analog crank rotation to expressive arcade controls.

## Key Questions for `r2` Promotion

1. **Rust Toolchain & Simulator Parity**: Audit current `playdate-rs` / `crankstart` build ergonomics inside Nix dev shells.
2. **1-Bit Aesthetic for ROC Arcade**: Extract reusable Bayer/Atkinson dithering shaders or palette presets for `#28437` arcade titles.

## Primary Citations

- [Gamedev City Archive — Playdate _Castle Kellmore_ Rendering](https://gamedev.city/archive.html)
