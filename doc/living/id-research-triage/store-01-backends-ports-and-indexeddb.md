# Research-Inventory Triage — Store & Data Part 1: Backends, Ports, & IndexedDB

- **Snapshot commit**: `aadb96b5c734c840c4e6e09b444dee21c3342af9`
- **Generated (UTC)**: `2026-12-09T20:52:02Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 11 un-issued `store-and-data` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0011`, `IDEA-0030`, `IDEA-0032`, `IDEA-0159`, `IDEA-0165`, `IDEA-0171`, `IDEA-0184`, `IDEA-0187`, `IDEA-0443`, `IDEA-0444`, `IDEA-0555`).
- **Dedupe evidence**: Checked live GitHub issues (`#21512`, `#21498`, `#9082`, `#5803`, `#5807`, `#5824`) and `pkgs/id/crates/id-store/src/` (`turso.rs:39`, `store_traits.rs:623`, `port_adapter.rs:33`).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (11 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                        |
| ----------- | ---- | ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0011` | 1    | **Clustered -> Packet S1-A** | Adopt IndexedDB request-batch profile v2 with whole-database atomic commit (`#9082` verdict).                                                  |
| `IDEA-0030` | 2    | **Clustered -> Packet S1-B** | Port `id-events` ingest semantics onto Turso row layer as `EventStoreBackend` (E6, `turso.rs:39`).                                             |
| `IDEA-0032` | 2    | **Clustered -> Packet S1-D** | Staged store decomposition: Redis hot store + system-of-record SQLite export path (`#5807`, `#5824`).                                          |
| `IDEA-0159` | 3    | **Clustered -> Packet S1-A** | Browser transaction atomicity proof (abort multi-store IndexedDB tx after first provisional write, retry idempotently across concurrent tabs). |
| `IDEA-0165` | 3    | **Clustered -> Packet S1-C** | Foreign-store adapter contract and CI interop-matrix conformance harness (`#5803`).                                                            |
| `IDEA-0171` | 3    | **Clustered -> Packet S1-A** | IndexedDB fixture and conformance changes (`port-v1.json` active row, profile-keyed expectations, unique profile-to-verifier mapping).         |
| `IDEA-0184` | 3    | **Clustered -> Packet S1-C** | Trait-store topic-membership operations (`associate_tx`, `remove_tx`, `resolve_topics`, `topics` in `store_traits.rs:623`).                    |
| `IDEA-0187` | 3    | **Clustered -> Packet S1-C** | Wire `port_adapter` into `id-store/src/lib.rs` public exports (slice `9110-09`, `port_adapter.rs:33`).                                         |
| `IDEA-0443` | 3    | **Clustered -> Packet S1-D** | Evaluate Redpanda alongside NATS as a replication spine / graph-change feed store backend.                                                     |
| `IDEA-0444` | 3    | **Deduped -> open `#21512`** | Parquet and S3 object-bucket cold-history/backup adapters are covered by `#21512`.                                                             |
| `IDEA-0555` | 2    | **Deduped -> open `#21498`** | Operator-chosen `[storage.needs]` declaration contract in `app.toml` is verbatim `#21498`.                                                     |

## 2. Issue-Ready Packets

### Packet S1-A: IndexedDB request-batch profile v2, multi-store atomicity proof, and conformance wiring

- **Proposed title**: `feat(id-store): adopt IndexedDB request-batch profile v2 with multi-store atomicity proof and port-v1 conformance wiring`
- **Covers**: `IDEA-0011`, `IDEA-0159`, `IDEA-0171`
- **Problem statement**: The browser record-store adapter needs the contract v2 IndexedDB request-batch profile with whole-database atomic commit, a real multi-store abort/retry + concurrent-tab idempotency proof, and active `port-v1.json` conformance expectations enforcing a unique profile-to-verifier mapping.
- **Dedupe evidence**: Checked open `id-store` issues; `#21498` covers `[storage.needs]` declarations, not the IndexedDB v2 adapter or `port-v1.json` conformance fixtures.
- **Acceptance sketch**:
  1. Promote the `indexeddb` row in `port-v1.json` to active and enforce unique profile-to-verifier mapping in Rust conformance tests.
  2. Add browser test proving aborted multi-store IndexedDB writes leave zero partial state and concurrent-tab retries with the same operation ID apply once.

### Packet S1-B: Port `id-events` ingest semantics onto Turso as `EventStoreBackend`

- **Proposed title**: `feat(id-store): port id-events ingest semantics onto Turso row layer as EventStoreBackend (E6)`
- **Covers**: `IDEA-0030`
- **Problem statement**: `pkgs/id/crates/id-store/src/turso.rs:39` is not yet an `EventStoreBackend`; verification, fork handling, waiting pool, and resolution semantics must be ported onto the Turso row layer without forking `id-events` semantics.
- **Dedupe evidence**: Checked open `id-store` issues; no active issue tracks E6 Turso `EventStoreBackend` parity.
- **Acceptance sketch**:
  1. Implement `EventStoreBackend` on the Turso adapter reusing `id-events` verification, fork, and waiting-pool logic.
  2. Run the shared `EventStoreBackend` conformance suite against Turso in CI.

### Packet S1-C: Wire `port_adapter` public exports, foreign-store conformance harness, and trait-store topic ops

- **Proposed title**: `feat(id-store): wire port_adapter public exports, foreign-store conformance harness, and trait-store topic-membership ops`
- **Covers**: `IDEA-0165`, `IDEA-0187`, `IDEA-0184`
- **Problem statement**: `port_adapter.rs:33` is still excluded from `id-store/src/lib.rs`, foreign-store adapters lack a single CI interop-matrix conformance harness (`#5803`), and `store_traits.rs:623` leaves `associate_tx`, `remove_tx`, `resolve_topics`, and `topics` unimplemented.
- **Dedupe evidence**: Checked open `id-store` issues; none cover `port_adapter` public wiring (`9110-09`) or `store_traits.rs:623` topic methods.
- **Acceptance sketch**:
  1. Export `port_adapter` publicly in `id-store/src/lib.rs` and run the conformance matrix across registered store adapters.
  2. Implement or explicitly finalize `associate_tx`, `remove_tx`, `resolve_topics`, and `topics` on the trait store with tests.

### Packet S1-D: Evaluate staged Redis hot-store and Redpanda graph-change feed backends

- **Proposed title**: `design(id-store): evaluate staged Redis hot-store and Redpanda graph-change feed backends behind store ports`
- **Covers**: `IDEA-0032`, `IDEA-0443`
- **Problem statement**: Hosted deployments need an architecture decision on whether Stage-A Redis hot-store + SQLite export (`#5807`, `#5824`) and Redpanda (vs NATS) graph-change feed adapters merit implementation behind ID's store ports.
- **Dedupe evidence**: Checked open issues (`#21512` covers Parquet/S3/Litestream, not Redis hot-store or Redpanda feeds).
- **Acceptance sketch**:
  1. Produce a short trade-off ADR comparing Redis hot-store + SQLite export and Redpanda vs NATS against store-port conformance invariants.
  2. Either open bounded adapter implementation slices or mark deferred with explicit trigger thresholds.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0011` | 1 | **Clustered -> Packet S1-A** | Adopt IndexedDB request-batch profile v2 with whole-database atomic commit (`#9082` verdict). |
     | `IDEA-0030` | 2 | **Clustered -> Packet S1-B** | Port `id-events` ingest semantics onto Turso row layer as `EventStoreBackend` (E6, `turso.rs:39`). |
     | `IDEA-0032` | 2 | **Clustered -> Packet S1-D** | Staged store decomposition: Redis hot store + system-of-record SQLite export path (`#5807`, `#5824`). |
     | `IDEA-0159` | 3 | **Clustered -> Packet S1-A** | Browser transaction atomicity proof (abort multi-store IndexedDB tx after first provisional write, retry idempotently across concurrent tabs). |
     | `IDEA-0165` | 3 | **Clustered -> Packet S1-C** | Foreign-store adapter contract and CI interop-matrix conformance harness (`#5803`). |
     | `IDEA-0171` | 3 | **Clustered -> Packet S1-A** | IndexedDB fixture and conformance changes (`port-v1.json` active row, profile-keyed expectations, unique profile-to-verifier mapping). |
     | `IDEA-0184` | 3 | **Clustered -> Packet S1-C** | Trait-store topic-membership operations (`associate_tx`, `remove_tx`, `resolve_topics`, `topics` in `store_traits.rs:623`). |
     | `IDEA-0187` | 3 | **Clustered -> Packet S1-C** | Wire `port_adapter` into `id-store/src/lib.rs` public exports (slice `9110-09`, `port_adapter.rs:33`). |
     | `IDEA-0443` | 3 | **Clustered -> Packet S1-D** | Evaluate Redpanda alongside NATS as a replication spine / graph-change feed store backend. |
     | `IDEA-0444` | 3 | **Deduped -> open `#21512`** | Parquet and S3 object-bucket cold-history/backup adapters are covered by `#21512`. |
     | `IDEA-0555` | 2 | **Deduped -> open `#21498`** | Operator-chosen `[storage.needs]` declaration contract in `app.toml` is verbatim `#21498`. |
