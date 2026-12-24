---
slug: ggrs-blake3-checksum-desync-harness-for-roc-arcade
title: "Designing a GGRS + BLAKE3 MatchState Checksum Desync Harness for ROC Arcade (#28437)"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md
---

# Designing a `GGRS` + `BLAKE3` `MatchState` Checksum Desync Harness for `ROC Arcade` (`#28437`)

## Starter Summary

Applies [`GGRS` safe-Rust rollback + serialized `MatchState` byte-diff desync detection](ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md) to `ROC Arcade` (`#28437`) CI replay tests and P2P netplay (`Iroh`/WebRTC).

## Key Questions for `r2` Promotion

1. **SyncTestSession in CI**: Run `GGRS` `SyncTestSession` with forced rollback depth `4`–`8` on every cartridge PR to prove 100% determinism before merge.
2. **Audio Suppression**: Mute or cross-fade audio SFX during re-simulated rollback frames.

## Primary Citations

- [GitHub — `gschup/ggrs`](https://github.com/gschup/ggrs)
