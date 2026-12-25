# Research-Inventory Triage — Sync & Transport Part 1: Handshake, Range Sync, & Anti-Entropy

- **Snapshot commit**: `9198bf5c85e48d85a3ad0d3a1af11a8d26623219`
- **Generated (UTC)**: `2026-12-09T21:04:43Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 11 un-issued `sync-and-transport` + `sync` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0013`, `IDEA-0014`, `IDEA-0188`, `IDEA-0190`, `IDEA-0198`, `IDEA-0202`, `IDEA-0206`, `IDEA-0207`, `IDEA-0208`, `IDEA-0216`, `IDEA-0504`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21531`, `#21527`, `#21548`, `#5800`) and `pkgs/id/crates/id-core/src/sync_method.rs:18`, `pkgs/id/crates/id-sync/src/federation/slices/b09_anti_entropy.rs:40`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (11 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                                                       |
| ----------- | ---- | ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0013` | 1    | **Clustered -> Packet Y1-A** | One `/id-sync/1` ALPN handshake with range transfer as a method inside it through a per-call lock store seam (replacing `/iroh-meta/3` + `/id-envelope/1`).                   |
| `IDEA-0014` | 1    | **Clustered -> Packet Y1-D** | Strict store-port boundaries (record, blob, event, world, object-bucket, message-stream, transport): serve one port or return structured unsupported, never silently emulate. |
| `IDEA-0188` | 3    | **Clustered -> Packet Y1-C** | Real event and blob read-access policy for shared knowledge layer (writer-set views are not read access control).                                                             |
| `IDEA-0190` | 3    | **Clustered -> Packet Y1-B** | Anti-entropy merging mechanism beyond conflict reports (S1.39, `b09_anti_entropy.rs:40`).                                                                                     |
| `IDEA-0198` | 3    | **Clustered -> Packet Y1-B** | Heads rule: cap 32, author's latest always named, merge on overflow to bound storm costs.                                                                                     |
| `IDEA-0202` | 3    | **Clustered -> Packet Y1-B** | Lazy history with `recent:N` welcome (default 32, 128 churn preset) for new members.                                                                                          |
| `IDEA-0206` | 3    | **Clustered -> Packet Y1-C** | Partial replication with existence privacy (`#5800`): references to unheld objects are a designed state, not an error.                                                        |
| `IDEA-0207` | 3    | **Clustered -> Packet Y1-A** | Production group-sync initiator with difference estimator and persisted per-topic/peer sync completion (`sync_method.rs:18`).                                                 |
| `IDEA-0208` | 3    | **Clustered -> Packet Y1-A** | Wire `SyncMethod::Range` under unified handshake through a per-call lock store seam rather than a global store lock.                                                          |
| `IDEA-0216` | 3    | **Clustered -> Packet Y1-A** | Sync method crossover: Range above ~3.5%, LogSync below, with K and T kept local and validated.                                                                               |
| `IDEA-0504` | 2    | **Clustered -> Packet Y1-C** | Scoped comparison fixture: Willow area-of-interest vs B09 anti-entropy on disclosed-fields transcripts (indistinguishable outside grant).                                     |

## 2. Issue-Ready Packets

### Packet Y1-A: Unified `/id-sync/1` handshake, per-call lock range seam, and production group-sync initiator

- **Proposed title**: `feat(id-sync,id-core): unify /id-sync/1 handshake with per-call lock range seam and production group-sync initiator`
- **Covers**: `IDEA-0013`, `IDEA-0207`, `IDEA-0208`, `IDEA-0216`
- **Problem statement**: The wire still splits `/iroh-meta/3` and `/id-envelope/1`, `SyncMethod::Range` needs a per-call lock store seam, and `sync_method.rs:18` lacks a production group-sync initiator with a difference estimator, persisted per-topic/peer completion state, and validated 3.5% Range-vs-LogSync crossover selection.
- **Dedupe evidence**: `#21531` implements WGPS Confidential Sync (PIO + 3D-RBSR) on `/id-sync/1`, while the base `/id-sync/1` ALPN unification, per-call lock store seam, and production group-sync initiator/persisted estimator remain un-issued.
- **Acceptance sketch**:
  1. Consolidate `/iroh-meta/3` and `/id-envelope/1` under `/id-sync/1` with `SyncMethod::Range` wired through a per-call lock seam.
  2. Implement the production group-sync initiator with persisted per-topic/peer completion and deterministic 3.5% crossover tests.

### Packet Y1-B: Anti-entropy divergent-version merging, 32-head overflow cap, and `recent:N` lazy welcome

- **Proposed title**: `feat(id-sync): add anti-entropy divergent-version merging, 32-head overflow cap, and recent:N lazy welcome`
- **Covers**: `IDEA-0190`, `IDEA-0198`, `IDEA-0202`
- **Problem statement**: `b09_anti_entropy.rs:40` emits conflict reports without merging divergent versions (S1.39), event heads need a hard cap of 32 (always naming the author's latest and merging on overflow), and new members need `recent:N` lazy history welcome (default 32, 128 churn preset) instead of full history.
- **Dedupe evidence**: Checked open `id-sync` issues; none own B09 merging, the 32-head cap, or `recent:N` lazy welcome.
- **Acceptance sketch**:
  1. Implement deterministic divergent-version merge resolution in `b09_anti_entropy.rs` and enforce the 32-head cap on ingest/emit.
  2. Add `recent:N` welcome negotiation with default-32 and churn-128 presets plus integration tests.

### Packet Y1-C: Event/blob read-access policy, partial replication with existence privacy (`#5800`), and AoI-vs-B09 non-disclosure fixture

- **Proposed title**: `feat(id-sync,id-core): enforce event/blob read-access policy, partial replication existence privacy (#5800), and AoI-vs-B09 transcript fixture`
- **Covers**: `IDEA-0188`, `IDEA-0206`, `IDEA-0504`
- **Problem statement**: Writer-set views are not read access control; shared knowledge sync needs an explicit event and blob read-access policy, partial replication where unheld references are a normal designed state (`#5800`), and a disclosed-fields comparison fixture proving Willow area-of-interest and B09 anti-entropy leak zero facts outside the granted scope.
- **Dedupe evidence**: `#21531` covers WGPS PIO + 3D-RBSR transport, not the shared-knowledge read-access policy, `#5800` unheld-reference partial replication contract, or the AoI-vs-B09 non-disclosure transcript fixture.
- **Acceptance sketch**:
  1. Enforce event/blob read-access policy at sync offer/fetch boundaries and treat unheld object references as first-class non-error states.
  2. Add the AoI-vs-B09 disclosed-fields transcript fixture asserting bit-identical public protocol fields when out-of-grant facts differ.

### Packet Y1-D: Enforce strict store-port boundaries without silent weaker emulation

- **Proposed title**: `test(id-store,id-sync): enforce strict per-port adapter boundaries returning structured unsupported results`
- **Covers**: `IDEA-0014`
- **Problem statement**: Record, blob, event, world, object-bucket, message-stream, and transport ports must remain strictly separated so adapters either serve their declared port or return a structured `Unsupported` error rather than silently emulating weaker semantics.
- **Dedupe evidence**: Checked open architecture/store issues; no conformance gate enforces zero silent cross-port emulation.
- **Acceptance sketch**:
  1. Add trait/conformance checks verifying each adapter declares its exact port set and returns typed `Unsupported` for unimplemented ports.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0013` | 1 | **Clustered -> Packet Y1-A** | One `/id-sync/1` ALPN handshake with range transfer as a method inside it through a per-call lock store seam (replacing `/iroh-meta/3` + `/id-envelope/1`). |
     | `IDEA-0014` | 1 | **Clustered -> Packet Y1-D** | Strict store-port boundaries (record, blob, event, world, object-bucket, message-stream, transport): serve one port or return structured unsupported, never silently emulate. |
     | `IDEA-0188` | 3 | **Clustered -> Packet Y1-C** | Real event and blob read-access policy for shared knowledge layer (writer-set views are not read access control). |
     | `IDEA-0190` | 3 | **Clustered -> Packet Y1-B** | Anti-entropy merging mechanism beyond conflict reports (S1.39, `b09_anti_entropy.rs:40`). |
     | `IDEA-0198` | 3 | **Clustered -> Packet Y1-B** | Heads rule: cap 32, author's latest always named, merge on overflow to bound storm costs. |
     | `IDEA-0202` | 3 | **Clustered -> Packet Y1-B** | Lazy history with `recent:N` welcome (default 32, 128 churn preset) for new members. |
     | `IDEA-0206` | 3 | **Clustered -> Packet Y1-C** | Partial replication with existence privacy (`#5800`): references to unheld objects are a designed state, not an error. |
     | `IDEA-0207` | 3 | **Clustered -> Packet Y1-A** | Production group-sync initiator with difference estimator and persisted per-topic/peer sync completion (`sync_method.rs:18`). |
     | `IDEA-0208` | 3 | **Clustered -> Packet Y1-A** | Wire `SyncMethod::Range` under unified handshake through a per-call lock store seam rather than a global store lock. |
     | `IDEA-0216` | 3 | **Clustered -> Packet Y1-A** | Sync method crossover: Range above ~3.5%, LogSync below, with K and T kept local and validated. |
     | `IDEA-0504` | 2 | **Clustered -> Packet Y1-C** | Scoped comparison fixture: Willow area-of-interest vs B09 anti-entropy on disclosed-fields transcripts (indistinguishable outside grant). |
