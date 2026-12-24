---
slug: roc-arcade-wasm4-style-memory-budget-and-auto-netplay
title: "Evaluating WASM-4-Style Bounded State Snapshots for Zero-Code #28437 ROC Arcade Netplay"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - wasm-4-fantasy-console-64kb-cartridge-and-automatic-rollback-netplay-2026.md
---

# Evaluating `WASM-4`-Style Bounded State Snapshots for Zero-Code `#28437` ROC Arcade Netplay

## Starter Summary

Explores borrowing [`WASM-4`'s bounded-state snapshot model](wasm-4-fantasy-console-64kb-cartridge-and-automatic-rollback-netplay-2026.md) for `#28437` ROC Arcade so every pure-Roc local-multiplayer cartridge gains instant save states and automatic rollback netplay.

## Key Questions for `r2` Promotion

1. **Snapshot Budget**: Define a per-game `Model` byte budget (`64 KB`–`512 KB`) and benchmark clone/serialize time at `60 Hz`.
2. **Transport Pairing**: Pair with `wtransport`/WebRTC input packets and `6`-frame ring buffers.

## Primary Citations

- [GitHub — `aduros/wasm4`](https://github.com/aduros/wasm4)
