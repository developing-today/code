---
slug: loro-1x-crdt-shallow-snapshots-fugue-movable-trees-and-time-travel-2026
title: "Loro 1.x CRDT (Oct 2026 Docs): Shallow Snapshots (70–90% Size Cut + PII Redaction), Fugue Rich Text, Cycle-Free Movable Trees & Rust/Wasm/Swift"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - loro-shallow-snapshots-and-movable-trees-vs-automerge-for-id.md
---

# `Loro 1.x` CRDT (Oct 2026 Docs): Shallow Snapshots (`70–90%` Size Cut + PII Redaction), `Fugue` Rich Text, Cycle-Free Movable Trees & Rust/Wasm/Swift

## Summary

**`Loro 1.x`** (`github.com/loro-dev/loro`, Rust core with JS/Wasm and Swift bindings) combines high-performance CRDT primitives—**`Fugue` text & rich text**, **cycle-free Movable Trees**, **deduplicating Movable Lists**, and **LWW Maps** with `ensure_mergeable_*` lazy child containers—with Git-like version control, fast time travel, and **Shallow Snapshots** (updated Oct 22, 2026 docs) that trim old operation history to shrink active documents by **`70–90%`** while enabling **permanent compliance redaction** of deleted sensitive fields.

## Architecture & Evolution

- **Core Semantic CRDT Types**:
  - **`Fugue` Text & Rich Text**: Minimizes interleaving on concurrent text edits.
  - **Movable Tree**: Mathematically prevents cyclic parent/child references during concurrent reparenting—crucial for outliners, scene graphs, and file trees!
  - **Movable List**: Guarantees an element moved concurrently by two peers never duplicates.
  - **LWW Map + `ensure_mergeable_*`**: Lazy child container creation prevents concurrent map-key initialization races from clobbering nested sub-documents.
- **Shallow Snapshots (Oct 22, 2026 Docs)**:
  - Analogous to `git clone --depth`: exports current state from a frontier (`doc.export({ mode: "shallow-snapshot", frontiers: doc.frontiers() })`), discarding prior history.
  - Cuts document size **`70–90%`** and permanently purges redacted/deleted PII (e.g., accidentally pasted secrets or SSNs) that would otherwise linger forever in an append-only CRDT log!

## Design Trade-Offs & Failure Modes

- **Coordination Required Before Trimming**: Peers still holding un-synced edits prior to the shallow-snapshot frontier cannot merge cleanly across a trimmed boundary unless synchronized first (best practice: archive full snapshot to cold storage, coordinate peers, then switch active doc to shallow snapshot).
- **No Range-Move Primitive**: `LoroText` does not support moving text ranges, and `LoroMovableList` moves only one element at a time.

## Cross-Platform, Wasm & Android Implications

- Single Rust core compiles natively for Linux/macOS/Windows/Android, Swift (`iOS`/`macOS`), and JS via Wasm—making it a direct, strong rival to `Automerge 3.5` for `id` hierarchical workspaces and `#28437` collaborative editors.

## Concrete Relevance to `developing-today/code`

- **CRDT Engine Shootout**: Compare **[`Loro` shallow snapshots & movable trees vs. `Automerge 3.5` for `id`](loro-shallow-snapshots-and-movable-trees-vs-automerge-for-id.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Loro 1.x` Rust/Wasm/Swift targets, `Fugue` text/rich text, cycle-free Movable Tree, deduplicating Movable List, `ensure_mergeable_*`, Shallow Snapshots (`70–90%` size reduction, PII redaction, peer-coordination requirement), and single-element `LoroMovableList` move constraint are verified from `loro.dev/docs/concepts/shallow_snapshots` (Oct 22, 2026) and `github.com/loro-dev/loro`.

## Primary Citations

- [Loro Docs — Shallow Snapshots (History Trimming & Compliance Redaction, Oct 22, 2026)](https://loro.dev/docs/concepts/shallow_snapshots)
- [GitHub — `loro-dev/loro` (`Fugue`, Movable Tree/List, Rust/Wasm/Swift)](https://github.com/loro-dev/loro)
