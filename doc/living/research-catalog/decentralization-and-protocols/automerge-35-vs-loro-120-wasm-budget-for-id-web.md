---
slug: automerge-35-vs-loro-120-wasm-budget-for-id-web
title: "Benchmarking Automerge 3.5 vs. Loro 1.20 Rust/Wasm Footprint & History Compaction for id"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md
---

# Benchmarking `Automerge 3.5` vs. `Loro 1.20` Rust/Wasm Footprint & History Compaction for `id`

## Starter Summary

Applies [the 2026 `Automerge 3.5` vs. `Loro 1.20` vs. `Yjs 13.6` CRDT comparison](automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md) to `id`'s local-first documents and browser Wasm budget.

## Key Questions for `r2` Promotion

1. **Memory & Sync**: Measure real `id` document RAM and sync delta size under `Automerge 3.5` vs. `Loro 1.20`.
2. **Compaction**: Define shallow-snapshot truncation rules so full-history CRDTs stay bounded on mobile/web.

## Primary Citations

- [PkgPulse — `Yjs` vs. `Automerge` vs. `Loro` (2026)](https://www.pkgpulse.com/guides/yjs-vs-automerge-vs-loro-crdt-libraries-2026)
