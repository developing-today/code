---
slug: rcheevos-style-declarative-achievements-and-leaderboards-for-roc-arcade
title: "Designing rcheevos-Style Declarative Achievements & Hardcore Leaderboards for ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - retroachievements-and-rcheevos-2025-2026-declarative-memory-triggers-array-vm-hardcore-mode-and-custom-hosts-2026.md
---

# Designing `rcheevos`-Style Declarative Achievements & Hardcore Leaderboards for `ROC Arcade`

## Starter Summary

Applies [`RetroAchievements` / `rcheevos`'s contiguous-array trigger evaluator, Hardcore/Softcore rules, offline queue, and `_hosted` custom-server APIs](retroachievements-and-rcheevos-2025-2026-declarative-memory-triggers-array-vm-hardcore-mode-and-custom-hosts-2026.md) to `ROC Arcade` (#28437).

## Key Questions for `r2` Promotion

1. **Named Telemetry vs. Raw Offsets**: Let `ROC Arcade` cartridges export named integer/enum telemetry counters so declarative achievement rules survive cartridge rebuilds.
2. **Offline-First Sync**: Queue Hardcore/Softcore unlocks locally via `id` / `Fleet` when offline and reconcile on reconnect.

## Primary Citations

- [GitHub — `RetroAchievements/rcheevos`](https://github.com/RetroAchievements/rcheevos)
