---
slug: loro-vs-automerge-3-rust-wasm-crdt-selection
title: "Loro 1.0 vs. Automerge 3.0: Selecting a Rust/Wasm CRDT Engine for id & launchpad"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - loro-10-eg-walker-fugue-movable-tree-shallow-snapshots-2026.md
---

# Loro `1.0` vs. Automerge `3.0`: Selecting a Rust/Wasm CRDT Engine for `id` & `launchpad`

## Starter Summary

Compares **[Loro `1.0`](loro-10-eg-walker-fugue-movable-tree-shallow-snapshots-2026.md)** (Eg-walker lazy blocks, built-in Movable Tree, Shallow Snapshots) against **Automerge `3.0`** (columnar compression, Keyhive E2EE ecosystem) to establish a clear selection rubric for `id` and `launchpad`.

## Key Questions for `r2` Promotion

1. **Wasm Bundle & Cold-Load Benchmark**: Measure Wasm `.gz` size, 100k-op import time, and RAM footprint for both engines on identical `id` document traces.
2. **Movable Tree Requirement**: Determine whether `id`/`launchpad` folder/outline trees require Loro's native Kleppmann Movable Tree or can stay flat key-value maps.

## Primary Citations

- [Loro Blog — Loro 1.0 Architecture & Benchmarks](https://loro.dev/blog/v1.0)
