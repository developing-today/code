---
slug: deterministic-fixed-point-physics-roc-rust
title: "Bit-Exact Deterministic Fixed-Point Physics & Snapshot Serialization for Roc/Rust Rollback Netplay"
category: protocols-standards
lane: games-and-engines
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - ggrs-ggpo-rollback-netcode-wasm-determinism-2026.md
---

# Bit-Exact Deterministic Fixed-Point Physics & Snapshot Serialization for Roc/Rust Rollback Netplay

## Starter Summary

To run [GGRS rollback netcode](ggrs-ggpo-rollback-netcode-wasm-determinism-2026.md) across `x86_64`, `arm64` (Android/Apple Silicon), and `wasm32` without state desyncs, ROC Arcade simulations need deterministic integer/fixed-point arithmetic (`I32`/`I64` Q16.16) and canonical BLAKE3 state-hash verification.

## Key Questions for `r2` Promotion

1. **Cross-Arch Float vs. Fixed-Point**: Audit whether Wasm relaxed-SIMD or `libm` trig drift breaks cross-platform float determinism in Roc/Rust.
2. **Snapshot Size Budget**: Design compact state serialization keeping per-frame snapshots `< 16 KB` for 60 Hz rollback.

## Primary Citations

- [Nethercore — Deterministic WASM Games with GGRS Rollback Netcode](https://mcpmarket.com/es/tools/skills/nethercore-game-development)
