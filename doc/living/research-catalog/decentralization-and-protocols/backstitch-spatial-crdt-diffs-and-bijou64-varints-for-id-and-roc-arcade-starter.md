# Starter Draft: Backstitch Spatial CRDT Diffs & Bijou64 Canonical Varints for `id` and ROC Arcade

- **Slug**: `backstitch-spatial-crdt-diffs-and-bijou64-varints-for-id-and-roc-arcade-starter`
- **Category**: Local-First & CRDTs
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Parent Article**: [Backstitch, Subduction & Bijou64 (2026)](./backstitch-automerge-godot-collab-and-subduction-bijou64-2026.md)
- **Tracking**: `Refs #20785`

## Scope & Hypothesis

Evaluate two concrete Ink & Switch patterns for `developing-today/code`:

1. **ROC Arcade / Collaborative Game Authoring**: Prototype a self-hosted Automerge sync server + browser Webviewer preview workflow inspired by Backstitch so contributors can branch scene/level assets and share instant playable branch links while still committing milestones to Git.
2. **`id` Wire Hygiene**: Evaluate `bijou64` (`crates.io`, dual MIT/Apache-2.0) for canonical integer encoding in signed `id` sync envelopes and capability tokens so non-canonical varint malleability is impossible by construction.

## Open Questions

- How does `bijou64` decode/encode throughput compare against LEB128 and QUIC varints on 1M-entry `id` sync frames in Rust and Wasm?
- What minimal scene/asset schema in ROC Arcade benefits most from structured CRDT branching vs. plain Git commits?
