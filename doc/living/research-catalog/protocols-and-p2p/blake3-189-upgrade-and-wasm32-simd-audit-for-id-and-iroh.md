---
slug: blake3-189-upgrade-and-wasm32-simd-audit-for-id-and-iroh
title: "Upgrading to blake3 >= 1.8.9 & Auditing wasm32_simd / zeroize Flags Across id, iroh-blobs & ROC Arcade"
category: protocols-and-p2p
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - blake3-180-to-189-2025-2026-hazmat-chaining-values-for-bao-iroh-wasm32-simd-20pct-speedup-no-std-x86-detect-and-avx-overread-fix-2026.md
---

# Upgrading to `blake3 >= 1.8.9` & Auditing `wasm32_simd` / `zeroize` Flags Across `id`, `iroh-blobs` & `ROC Arcade`

## Starter Summary

Applies [`BLAKE3 1.8.0`–`1.8.9` (`blake3::hazmat`, `+20%` `wasm32_simd`, `no_std` x86 detect, AVX2/AVX-512 overread fix)](blake3-180-to-189-2025-2026-hazmat-chaining-values-for-bao-iroh-wasm32-simd-20pct-speedup-no-std-x86-detect-and-avx-overread-fix-2026.md) to the `developing-today/code` Rust workspace.

## Key Questions for `r2` Promotion

1. **Guard-Page Safety**: Bump workspace `blake3` to `>= 1.8.9` to pick up the AVX2/AVX-512 overread fix.
2. **Browser Hashing**: Benchmark `wasm32_simd` blob verification throughput in `id` web clients.

## Primary Citations

- [GitHub — `BLAKE3-team/BLAKE3` Releases](https://github.com/BLAKE3-team/BLAKE3/releases/)
