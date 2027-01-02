# Research-Inventory Triage — Data: Store Profiles, Blob Tiers, & Graph-Read Contracts

- **Snapshot commit**: `6eab8fe82a7d5d9487fffc7065b8a9d5181254ee`
- **Generated (UTC)**: `2026-12-10T00:16:04Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: All 11 un-issued `data` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0492`, `IDEA-0493`, `IDEA-0494`, `IDEA-0495`, `IDEA-0496`, `IDEA-0497`, `IDEA-0498`, `IDEA-0499`, `IDEA-0501`, `IDEA-0503`, `IDEA-0505`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21500`, `#21506`, `#21512`, `#21519`, `#21460`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (2026-12-30, verified at `93629170ec`)**: Packets `D1-A`, `D1-C`, and `D1-D` plus related live-query, cursor-resume, and accelerator slices have landed since the `2026-12-10` snapshot (`6eab8fe82a`), and `pkgs/id/book/research/idea-inventory.toml` statuses have been updated:
>
> - **Packet `D1-A` (`IDEA-0494`, `IDEA-0499`, `#22834`, `status = "partially-landed"`)**: Two-tier local + S3-compatible blob backend landed in `pkgs/id/crates/id-store/src/tiered_blobs.rs` (352 lines: `TieredBlobs`, `ObjectTier`, `WritePolicy`, `TierStats` implementing `BlobBackend` behind `pkgs/id/crates/id-store/src/content_store.rs`, 771 lines), and cross-namespace reachability GC landed in `pkgs/id/crates/id-store/src/shared_blob_reachability.rs` (378 lines: `ReachabilityLedger`, `SweepPlan`, `ReachabilityError`, `MIN_GRACE_SECS = 86_400`, `tier2_key`, `verify_read`; alongside `pkgs/id/crates/id-store/src/graph_gc.rs`, 1,848 lines).
> - **Packet `D1-C` (`IDEA-0498`, `status = "partially-landed"`) & Packet `D1-D` (`IDEA-0503`, `status = "partially-landed"`)**: Path-set graph reads landed in `pkgs/id/crates/id-core/src/graph/path_set.rs` (516 lines, `#23395`: `GraphPath`, `PathSetRequest`, `PathOutcome`, `MAX_PATHS = 256`, `MAX_HOPS = 16`, `MAX_FAN_OUT = 1024`), and per-namespace revocation-freshness contracts landed in `pkgs/id/crates/id-core/src/graph/read_freshness.rs` (286 lines: `FreshnessContract`, `PositionToken`, `PolicyView`, `FreshnessRefusal`, `FreshnessVerdict`, `check_read`, `ContractTable`).
> - **Landed entries in `idea-inventory.toml`**: `IDEA-0492`, `IDEA-0493`, `IDEA-0495` (Parquet snapshot export, `#21512`), `IDEA-0501` (cursor-resume authority recheck, `#18874` / `#10221`, covered by `pkgs/id/crates/id-core/tests/graph_query_reference.rs`, 920 lines: `version_1_cursor_bytes_are_refused`, `cursors_are_bound_to_their_query_and_frontier`), and `IDEA-0505` (`issues = [21460]`) are all now `status = "landed"`. Live graph subscriptions (`IDEA-0505` / `#21460`) live in `pkgs/id/crates/id-core/src/graph/live_sub.rs` (1,589 lines) and `pkgs/id/crates/id-core/src/graph/live_query.rs` (2,360 lines); `GraphAcceleratorPort` (`#21500`) first slice lives in `pkgs/id/crates/id-core/src/graph/accelerator.rs` (376 lines); and `StoreProfile` declarations live in `pkgs/id/crates/id-store/src/port_adapter.rs` (356 lines, `#10174`).
> - **Still open**: Packet `D1-B` (`IDEA-0496` hosted journal fan-out projection and broker evaluation, `status = "recorded"`) and `IDEA-0497` (`#21500` GraphBLAS prototype, `status = "recorded"`).

## 1. Entry Accounting Table (11 Entries)

| Entry ID    | Tier | Disposition                                           | Target Packet / Existing Issue / Reason                                                                                                                       |
| ----------- | ---- | ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0492` | 1    | **Flagged: `status=open-issue` (backfill TOML link)** | Declared store profile per namespace is already marked `status = "open-issue"` without an `issue` number; backfill TOML.                                      |
| `IDEA-0493` | 1    | **Flagged: `status=open-issue` (backfill TOML link)** | Journal-rebuild conformance test for every store profile is marked `status = "open-issue"` without an `issue` number; backfill TOML.                          |
| `IDEA-0494` | 2    | **Clustered -> Packet D1-A**                          | S3-compatible blob tier behind `content_store.rs` keyed by hash, with journal hash-verified replay as integrity check and local disk as first tier.           |
| `IDEA-0495` | 2    | **Deduped -> open `#21512`**                          | Parquet snapshot export per namespace is covered by `#21512` (tiered Parquet + Iceberg cold-history compactor on ObjectBucketPort).                           |
| `IDEA-0496` | 2    | **Clustered -> Packet D1-B**                          | Hosted journal fan-out projection with consumer-group cursors, evaluating Redpanda/NATS-class brokers strictly as projection transport.                       |
| `IDEA-0497` | 3    | **Deduped -> open `#21500`**                          | GraphBLAS sparse-matrix backlinks experiment is covered by `#21500` (SuiteSparse:GraphBLAS + LAGraph `GraphAcceleratorPort` prototype).                       |
| `IDEA-0498` | 2    | **Clustered -> Packet D1-C**                          | Falcor-style path-set graph reads across hosts with per-path failure semantics and journal-sequence staleness answers.                                        |
| `IDEA-0499` | 2    | **Clustered -> Packet D1-A**                          | Cross-namespace content-addressed blob store with journal-reachability GC generalizing `graph_gc.rs` to bytes.                                                |
| `IDEA-0501` | 1    | **Flagged: `status=open-issue` (backfill TOML link)** | Cursor-resume authority recheck is marked `status = "open-issue"` without an `issue` number (also covered by `#21519`); backfill TOML.                        |
| `IDEA-0503` | 2    | **Clustered -> Packet D1-D**                          | Per-namespace revocation-freshness contracts for graph reads (serve-and-name-position by default; fail-closed policy proof where required).                   |
| `IDEA-0505` | 2    | **Deduped -> open `#21519` / `#21460`**               | Live queries (declared query + journal position + attributed retractions) are covered by `#21519` (retraction table) and `#21460` (live-query subscriptions). |

## 2. Issue-Ready Packets

### Packet D1-A: S3-compatible content-store blob tier and cross-namespace reachability GC

- **Proposed title**: `feat(id-store): add S3-compatible blob tier behind content_store.rs and cross-namespace journal-reachability GC`
- **Covers**: `IDEA-0494`, `IDEA-0499`
- **Problem statement**: Local disk alone limits hosted blob durability, and per-namespace blob silos waste storage while risking premature deletion of shared content-addressed bytes.
- **Sources**: `pkgs/id/book/research/research-data.md (Track B, 2026-12-03)`
- **Acceptance criteria**:
  1. Implement an S3-compatible tier behind `content_store.rs` keyed by content hash with local disk as tier 1 and hash-verified journal replay.
  2. Share one content-addressed blob store across namespaces with reachability GC generalized from `graph_gc.rs` so no namespace can collect another's live blob.

### Packet D1-B: Hosted journal fan-out projection and broker-class transport evaluation

- **Proposed title**: `design(id-store): specify hosted journal fan-out projection with consumer-group cursors and evaluate broker-class log transports`
- **Covers**: `IDEA-0496`
- **Problem statement**: High-fan-out hosted readers need consumer-group-style cursors over a journal projection without introducing a second event source of truth beside the journal.
- **Sources**: `pkgs/id/book/research/research-data.md (Track B, 2026-12-03)`
- **Acceptance criteria**:
  1. Define the journal fan-out projection cursor contract building on envelope outbox cursors and benchmark Redpanda/NATS-class transports strictly as disposable projection pipes.

### Packet D1-C: Falcor-style path-set graph reads across disconnected and federated hosts

- **Proposed title**: `feat(id-graph): implement Falcor-style path-set graph reads with per-path error and journal-sequence staleness semantics`
- **Covers**: `IDEA-0498`
- **Problem statement**: Federated and intermittently connected clients need a path-set read shape where each host resolves against its own stores, failures isolate per path, and staleness is reported as a journal sequence.
- **Sources**: `pkgs/id/book/research/research-data.md (Track B, 2026-12-03)`
- **Acceptance criteria**:
  1. Define the path-set request/response schema and verify per-path error isolation plus explicit journal-sequence staleness stamps across multi-host fixtures.

### Packet D1-D: Per-namespace revocation-freshness contracts for graph reads

- **Proposed title**: `feat(id-graph,id-caps): add per-namespace revocation-freshness contracts (Zanzibar-style position tokens without global sequencer)`
- **Covers**: `IDEA-0503`
- **Problem statement**: Graph reads lack a per-namespace freshness contract distinguishing default serve-and-name-the-position offline reads from high-assurance fail-closed policy proof requirements.
- **Sources**: `pkgs/id/book/research/research-graph-access.md (Track C, 2026-12-03)`
- **Acceptance criteria**:
  1. Extend namespace store/policy profiles with revocation-freshness bounds and verify both default position-stamped reads and fail-closed enforcement on stale policy views.

## 3. Fleet Schedule Registry Cross-Reference

Scheduled CI, backup, and drift workflows for `developing-today/code` are catalogued in [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 4 — GitHub Actions schedules, L765–L886). At snapshot `ba47d49f1173702255d5ef33ebdc4a4a4d87d561` (`2027-01-02T12:04:00Z`), Surface 4 accounted for `103/104` top-level `on.schedule` workflows across `199` `.github/workflows/*.yml` files (`.github/workflows/tofu-cloudflare.yml` unregistered). No `id-store`, `id-core`, or workflow files were modified by this doc-only cross-reference.
