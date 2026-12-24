# Cambria Bidirectional Schema Lenses for Local-First CRDT Evolution

- **Status:** `Starter Draft — Pending Dedicated Research Run (r1)`
- **Category:** `topic-concept`
- **Lane:** `lane-2 (decentralization-and-protocols)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`local-first-crdt-tombstone-compaction-schema-evolution.md`](local-first-crdt-tombstone-compaction-schema-evolution.md), [`crdts-vs-operational-transform.md`](crdts-vs-operational-transform.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

**Project Cambria** (Ink & Switch, 2020) is a research framework for decentralized schema evolution using **bidirectional lenses** declared in YAML/JSON to translate documents, incremental JSON Patches, and JSON Schemas across a graph of schema versions so old and new local-first clients can collaborate on the same CRDT document simultaneously ([Project Cambria — Ink & Switch](https://www.inkandswitch.com/cambria/), [`inkandswitch/cambria-project`](https://github.com/inkandswitch/cambria-project)).

## 2. Architecture / Mechanics (Starter Summary)

- **Patch-level translation**: Cambria atomizes documents into patches, applies composable forward/reverse lenses along the shortest path in the schema graph, and reassembles target-schema documents while emitting TypeScript types and JSON Schema validators.
- **Pending deep research**: Performance overhead of patch-atomization vs. direct Rust/Wasm structural adapters, handling non-bijective cardinality/type conversions safely, and modern successors in Automerge/Jazz/Zero.

## 3. Related Entities & Relevance to `developing-today/code`

- Pairs with [`local-first-crdt-tombstone-compaction-schema-evolution.md`](local-first-crdt-tombstone-compaction-schema-evolution.md) to evaluate lightweight bidirectional adapters for `id`/`Super` document schema versions.

## 4. Primary Citations & Links

- [Project Cambria: Translate Your Data with Lenses — Ink & Switch](https://www.inkandswitch.com/cambria/)
- [`inkandswitch/cambria-project` — GitHub](https://github.com/inkandswitch/cambria-project)
