---
slug: deterministic-rollback-netcode-wasm-arcade
title: "Deterministic Rollback Netcode (GGPO/GGRS) in Wasm Arcade Engines"
category: topics-concepts
lane: games-and-engines
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - deterministic-replay-overlays.md
  - ../protocols-standards/id-run-v1.md
  - ../protocols-standards/webtransport-webrtc.md
  - ../software-tools/godot-46-to-48-libgodot-jolt-web-export.md
  - ../software-tools/raylib-60-c99-arcade-host-wasm-roc.md
---

# Deterministic Rollback Netcode (GGPO/GGRS) in Wasm Arcade Engines

## Starter Summary

**Rollback netcode** (pioneered by **GGPO** and implemented in pure safe Rust by **GGRS**) eliminates local input delay in fast-paced arcade and fighting games by predicting remote inputs, simulating immediately, and—on misprediction—restoring a saved state snapshot and resimulating up to the current frame within a single tick. Its sole hard prerequisite is **bit-exact deterministic simulation** (fixed-point math, seeded PRNG, fixed-tick physics) plus fast state serialization—the exact same foundation required for verifiable replays in [ID Run v1](../protocols-standards/id-run-v1.md) and [Deterministic Replay Overlays](deterministic-replay-overlays.md).

## Key Questions for `r2` Promotion

1. **Wasm & Cross-CPU Determinism**: Which WebAssembly floating-point instructions (NaN canonicalization, relaxed SIMD) break cross-browser determinism, and how small is the overhead of fixed-point (`I32F32`/integer) physics in Rust/Roc?
2. **Transport Layer**: How does GGRS over WebRTC DataChannels / [WebTransport](../protocols-standards/webtransport-webrtc.md) handle packet pacing, jitter buffers, and desync checksum detection in browser-to-browser arcade sessions?
3. **Snapshot Memory Budget**: What copy-on-write or flat-arena state layout keeps per-frame snapshots under `<0.1 ms` for 8-frame rollback windows in ROC Arcade Catalog games (`#28437`)?

## Primary Citations

- [Rollback Netcode: How It Works and When to Use It](https://crux.supercraft.host/blog/rollback-netcode-explained/)
- [GitHub Topics: rollback-netcode (GGPO / GGRS / Wasm)](https://github.com/topics/rollback-netcode)
