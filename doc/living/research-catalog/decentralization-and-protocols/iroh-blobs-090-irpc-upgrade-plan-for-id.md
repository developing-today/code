---
slug: iroh-blobs-090-irpc-upgrade-plan-for-id
title: "Migrating id to iroh-blobs 0.90+ irpc Namespace APIs & Decoupled Iroh 1.0 Protocols"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - iroh-090-canary-and-10-roadmap-2025-2026-protocol-decoupling-irpc-rewritten-iroh-blobs-and-browser-wasm-milestones-2026.md
---

# Migrating `id` to `iroh-blobs 0.90+` `irpc` Namespace APIs & Decoupled `Iroh 1.0` Protocols

## Starter Summary

Applies [`iroh-blobs v0.90`'s `irpc` store rewrite and `Iroh 1.0`'s protocol decoupling](iroh-090-canary-and-10-roadmap-2025-2026-protocol-decoupling-irpc-rewritten-iroh-blobs-and-browser-wasm-milestones-2026.md) to `id`'s P2P blob storage and Wasm peer build.

## Key Questions for `r2` Promotion

1. **Store Compatibility**: Map `id`'s existing blob tag/GC retention rules onto `iroh-blobs 0.90+` sub-APIs.
2. **Binary Footprint**: Measure dependency reduction when dropping unused `iroh-docs` / `iroh-gossip` crates.

## Primary Citations

- [Iroh Blog — `iroh-blobs v0.90` Upgrade Guide](https://www.iroh.computer/blog/iroh-blobs-0-90-changes)
