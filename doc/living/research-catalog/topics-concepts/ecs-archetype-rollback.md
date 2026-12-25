---
created: 2026-12-23
last-modified: 2026-12-23
revision: 1
---

# ECS Archetype Rollback (Snapshot-Friendly State)

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `topic-concept`
- **Tracking Issue(s):** `#29321, #28659, #28438, #27692`
- **Related Entries:** [`deterministic-replay-overlays.md`](deterministic-replay-overlays.md), [`zkvm-lockstep-replay-formats.md`](zkvm-lockstep-replay-formats.md), [`crdts-vs-operational-transform.md`](crdts-vs-operational-transform.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

Archetype-based Entity-Component Systems (ECS) store entities sharing the exact same component set contiguously in Structure-of-Arrays (SoA) tables. Pairing archetype storage with deterministic fixed-timestep stepping enables cheap ring-buffer snapshots and rollback netcode (GGPO-style) for real-time multiplayer and high-speed replay scrubbing.

## 2. Architecture / Mechanics / Specification

- **Contiguous Archetype Tables:** Each unique component signature maps to a table with flat typed columns; copying a tick snapshot reduces to `memcpy` over active columns plus entity-index metadata rather than pointer-graph serialization.
- **Dirty-Page / Delta Snapshots:** Checkpointing only mutated columns (or XOR-delta chunks against the prior keyframe) bounds RAM for 60 Hz rollback windows (e.g., 8–12 frames) and replay seek indices.
- **Determinism Invariants:** Requires canonical entity-ID allocation, deterministic iteration order (no randomized hash-map traversal), fixed-point or IEEE-754 strict math, and pure input transcripts separated from rendering/audio state.

## 3. State of the Art & Prior Art

- **Engines & Libraries:** Bevy ECS, Flecs, `hecs`, and GGPO / GGRS (`bevy_ggrs`) demonstrate rollback over flat component buffers; Factorio and StarCraft II lockstep engines pair deterministic command logs with periodic CRC desync checks.
- **Trade-offs:** Archetype migration (adding/removing components) costs row swaps; sparse-set ECSs handle frequent structural churn better at the expense of slightly less compact snapshots.
- **Limitations:** Snapshot size still grows linearly with active dynamic entities (e.g., falling-sand grids or particle sims require chunked dirty bitmaps or input-log replay from keyframes).

## 4. Related Entities for Recursive Discovery

- `fixed-point-determinism-wasm` — cross-CPU/runtime deterministic math for Roc/Wasm lockstep replay.
- `delta-compressed-keyframe-ring` — bounding memory and seek latency in multi-player replay overlays.

## Supplemental: Relevance to `developing-today/code`

Directly informs the deterministic replay overlay and lockstep targets in `#28438`, `id.run/v1` snapshot-restore contracts (`hasSnapshotRestore` in `pkgs/id-explorer/src/store.mjs` and `pkgs/id/scripts/roc_kit_catalog.py`), and pure Roc game simulation packages under `pkgs/id/packages/*`.

## Change log

- r1 (2026-12-23): Starter draft created during Pass 3 recursive exploration under `#29321` / `#28659` (pending dedicated research run).
