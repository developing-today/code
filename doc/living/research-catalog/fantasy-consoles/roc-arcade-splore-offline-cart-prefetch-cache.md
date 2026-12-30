---
slug: roc-arcade-splore-offline-cart-prefetch-cache
title: "Designing a SPLORE-Style Offline Cartridge Prefetch & Permanent Cache for #28437 ROC Arcade"
category: fantasy-consoles
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - pico-8-027-and-picotron-021-fantasy-workstation-offline-bbs-2026.md
---

# Designing a `SPLORE`-Style Offline Cartridge Prefetch & Permanent Cache for `#28437` ROC Arcade

## Starter Summary

Adapts [`PICO-8 0.2.7`'s `SPLORE` background prefetching and non-expiring `[CACHE]`](pico-8-027-and-picotron-021-fantasy-workstation-offline-bbs-2026.md) to `#28437` ROC Arcade using content-addressed BLAKE3/Iroh cartridge storage.

## Key Questions for `r2` Promotion

1. **Offline Metadata**: Embed signed title/author/controls metadata inside every cartridge bundle so cached carts never appear as bare IDs offline.
2. **Sandbox Policy**: Enforce strict capability isolation on untrusted community cartridges before execution.

## Primary Citations

- [Lexaloffle BBS — `PICO-8 0.2.7` Release Notes](https://www.lexaloffle.com/bbs/?tid=150992)
