---
title: "Bab / WILLIAM3 Constant-Size Length Proofs & Willow Confidential Sync for `id` (Starter)"
lane: "decentralization-and-protocols"
batch: "lane2-b061"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
---

# Bab / WILLIAM3 Constant-Size Length Proofs & Willow Confidential Sync for `id` (Starter)

> **Status**: `r1` starter draft seeded from [Bab & WILLIAM3 vs. BLAKE3 / `bao-tree` Verified Streaming (2026)](./bab-and-william3-vs-blake3-bao-tree-verified-streaming-2026.md).

## Goal
Evaluate adopting **Bab / `WILLIAM3`** on `id`'s Willow Confidential Sync payload channel while keeping **BLAKE3 / `bao-tree`** for `iroh-blobs` and Cloudflare/Nix artifact distribution ([`bao-tree` 16 KiB Outboard Bitfields & Willow'25](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)).

## Open Design Questions
- Measure wire overhead savings from Bab's left-label and lower-layer omission vs. `bao-tree` 16 KiB chunk groups on typical `id` mobile payloads (100 KB–50 MB).
- Confirm whether `id` needs dual-digest indexing (`WILLIAM3` for Willow entries, BLAKE3 for `iroh-blobs`) or a single storage-layer abstraction.
- Verify Android/Wasm SIMD throughput of `WILLIAM3` relative to upstream `blake3 1.8.9`.
