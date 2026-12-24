---
slug: roc-arcade-fixed-point-determinism-and-audio-rewind-contract
title: "Fixed-Point Determinism & Audio/Particle Decoupling Contract for #28437 ROC Arcade Rollback"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md
---

# Fixed-Point Determinism & Audio/Particle Decoupling Contract for `#28437` ROC Arcade Rollback

## Starter Summary

Specifies the day-1 determinism and presentation-event contract derived from [`GGPO` rollback architecture](ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md) for `#28437` ROC Arcade cartridges.

## Key Questions for `r2` Promotion

1. **Fixed-Point Math vs. Deterministic Float**: Verify whether `Roc`'s `Dec` / integer fixed-point types eliminate cross-CPU/Wasm drift at negligible CPU cost.
2. **Confirmed-Frame Audio**: Suppress or deduplicate audio/particle events emitted during speculative rollback ticks.

## Primary Citations

- [Edgegap — Rollback Netcode: How It Works and What It Costs (Sep 25, 2026)](https://edgegap.com/glossary/rollback-netcode)
