---
slug: loro-10-eg-walker-fugue-movable-tree-shallow-snapshots-2026
title: "Loro 1.0 (Rust/Wasm/Swift CRDT): Eg-walker Lazy Loading, Fugue Anti-Interleaving, Movable Trees & Shallow Snapshots"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - loro-vs-automerge-3-rust-wasm-crdt-selection.md
  - ../crosscutting/latency-ladder.md
---

# Loro `1.0` (Rust/Wasm/Swift CRDT): Eg-walker Lazy Loading, Fugue Anti-Interleaving, Movable Trees & Shallow Snapshots

## Summary

**Loro `1.0`** (`loro-dev/loro`, Rust core with JS/Wasm and Swift bindings) stabilizes a high-performance, local-first CRDT storage format combining **Eg-walker** (lazy block-based history/state loading for up to **100x faster imports**), **Fugue** text/rich-text anti-interleaving, **Kleppmann movable trees** (cycle-free hierarchical moves), movable lists, LWW maps, and **Shallow Snapshots** (`depth=1`, analogous to `git clone --depth=1`).

## Architecture & Evolution

- **Rich Built-In CRDT Suite**:
  - **Text & Rich Text (Fugue)**: Prevents concurrent character interleaving (avoiding garbled merges like `"1H2i3"` when `"123"` and `"Hi"` are inserted concurrently).
  - **Movable Tree**: Implements Martin Kleppmann et al.'s globally timestamp-ordered move algorithm—sequentially applying sorted move ops and safely skipping any move that would form a cycle, guaranteeing valid hierarchical trees for file directories, outliners, and scene graphs.
  - **Movable List & Maps**: Single-position concurrent list moves, LWW Maps, and lazy mergeable child containers (`ensure_mergeable_*`).
- **Eg-walker + Block Storage & Version Control**:
  - Traditional CRDTs force clients to load and reconstruct complete CRDT metadata before allowing edits. Built on **Eg-walker** (Joseph Gentle / Diamond-Types lineage), Loro `1.0` starts editing directly from `DocState` while storing `History/OpLog` and `DocState` in integrity-checked lazy blocks.
  - Supports Git-like time travel, conflict-free branching/merging, rebase/squash workflows, and **Shallow Snapshots** that truncate ancient history while preserving current state.

## Design Trade-Offs & Failure Modes

- **History Growth vs. Shallow Snapshots**: Retaining full Git-like `OpLog` history forever grows document size; apps must schedule Shallow Snapshot compaction (`depth=1`) while coordinating peers so stale offline devices can still resync cleanly.
- **Transport & E2EE Agnosticism**: Loro handles data convergence and encoding only—networking, relay discovery, and group encryption must be layered externally (e.g., over Iroh, NATS, or MLS/BeeKEM).

## Cross-Platform, Wasm & Android Implications

- Official **Rust, JS (via Wasm), and Swift** bindings; Android integration is straightforward via UniFFI over the Rust crate.

## Concrete Relevance to `developing-today/code`

- **Structured Local-First Docs & Outliners (`id`, `launchpad`, `atlas`)**: Loro `1.0`'s **Movable Tree** + **Fugue rich text** + **Shallow Snapshots** directly solve hierarchical workspace trees and collaborative documents without building custom cycle-resolution logic; see [Loro `1.0` vs. Automerge `3.0`](loro-vs-automerge-3-rust-wasm-crdt-selection.md).

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Loro `1.0` stable format, Rust/JS(Wasm)/Swift targets, Fugue text/rich text, Kleppmann movable tree cycle-skipping algorithm, movable list, LWW map, `ensure_mergeable_*`, Eg-walker lazy block architecture, and Shallow Snapshots (`depth=1`) are documented in `loro-dev/loro` and `loro.dev/blog/v1.0`. The "up to 100x faster import" figure is a vendor benchmark claim comparing against prior Loro versions and should be validated on our own document sizes.

## Primary Citations

- [GitHub — `loro-dev/loro` CRDT Library](https://github.com/loro-dev/loro)
- [Loro Blog — Loro 1.0 Architecture, Eg-walker & Shallow Snapshots](https://loro.dev/blog/v1.0)
- [Loro Blog — Movable Tree CRDTs & Loro's Implementation (Jul 18, 2024)](https://loro.dev/blog/movable-tree)
