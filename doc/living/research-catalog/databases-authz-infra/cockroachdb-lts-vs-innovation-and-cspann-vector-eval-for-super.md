---
slug: cockroachdb-lts-vs-innovation-and-cspann-vector-eval-for-super
title: "Evaluating CockroachDB LTS (v25.4+/v26.2+/v26.4) & C-SPANN Prefix-Partitioned Vector Search for Super & SpiceDB"
category: databases-authz-infra
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-24"
next_refresh_at: "2027-03-24"
related_items:
  - cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md
  - cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh.md
  - authzed-spicedb-materialize-and-openfga-authzen-2026-refresh.md
  - cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md
---

# Evaluating `CockroachDB` LTS (`v25.4+`/`v26.2+`/`v26.4`) & `C-SPANN` Prefix-Partitioned Vector Search for `Super` & `SpiceDB`

## Executive Summary

Promoting this evaluation from starter notes to `r2` clarifies two concrete architectural decisions for `developing-today/code`:

1. **Release-track discipline**: Cockroach Labs' self-hosted and cloud support policy splits major releases into **Regular** (12 months Maintenance + 6 months Assistance, promoted to **LTS** for 365 days Maintenance after first LTS patch + 365 days Assistance) and **Innovation** (180 days Maintenance only, zero Assistance window, and no direct Innovation-to-Innovation upgrades). Starting with **`v26.4`**, CockroachDB adds an **annual `.4`-to-`.4` skip-level upgrade path** (`v26.4` → `v27.4` → `v28.4`), allowing `Super` and `Fleet` clusters to standardize on one LTS-to-LTS upgrade per year once on `v26.4+` (while `v26.2` LTS remains the current enterprise stability baseline as of December 2026).
2. **`C-SPANN` vs. `PostgreSQL` + `pgvector` and `SpiceDB` backing datastore**: `C-SPANN` (`USING cspann`, with `hnsw` aliased to `cspann`) embeds range-sharded, disk-backed, prefix-partitioned approximate nearest neighbor (ANN) search directly inside CockroachDB's KV layer with `pgvector`-compatible operators (`<->`, `<=>`, `<#>`). It eliminates per-node multi-GB in-memory HNSW warm-up, but carries real operational constraints—most notably write-blocking backfills on non-empty tables, no `IMPORT INTO` on vector-indexed tables, degradation under large batched `VECTOR` inserts, and equality-only prefix-column matching. Meanwhile, for `SpiceDB`, CockroachDB is AuthZed's recommended multi-region datastore with exclusive **Relationship Integrity** HMAC signing, yet requires explicit `--datastore-tx-overlap-strategy` tuning and `ZedToken` (`at_least_as_fresh`) discipline because `fully_consistent` does not guarantee read-after-write consistency across nodes within `max_offset` (default `500ms`).

## Architecture, History & Evolution

### Release Policy & Annual Upgrade Cadence

Per Cockroach Labs' [Release Support Policy](https://docs.cockroachlabs.com/docs/releases/release-support-policy) and [Releases Overview](https://docs.cockroachlabs.com/docs/releases):

| Release Track                  | Maintenance Window            | Assistance Window          | Direct Upgrade Targets                                      | Operational Fit                                  |
| ------------------------------ | ----------------------------- | -------------------------- | ----------------------------------------------------------- | ------------------------------------------------ |
| **Regular (GA)**               | 365 days from `.0` GA         | 180 days after Maintenance | Next Innovation or next Regular                             | Standard baseline prior to LTS nomination        |
| **Regular (LTS)**              | 365 days from first LTS patch | 365 days after Maintenance | Next Innovation, next Regular, or next `.4` (from `v26.4+`) | Recommended for `Super`, `Fleet`, and `SpiceDB`  |
| **Innovation (`.1`/`.3`)**     | 180 days from `.0` GA         | None (immediate EOL)       | Next Regular only (never Innovation → Innovation)           | Avoid for long-lived homelab/cloud clusters      |
| **Annual `.4` Hop (`v26.4+`)** | Same as Regular/LTS           | Same as Regular/LTS        | Direct `.4` → next year's `.4` (e.g., `v26.4` → `v27.4`)    | Best long-term low-churn cadence once on `v26.4` |

- **Current standings (Dec 2026)**: `v26.4` is the latest Regular GA release (and the first eligible for the annual `.4` → `.4` hop); `v26.2` (starting at `v26.2.7`) is the latest LTS-promoted release; `v25.4` LTS remains in extended maintenance. Note that upgrading directly from `v26.4` to `v27.4` replays all skipped major-version migrations and can take roughly **twice as long** to finalize as a single-hop upgrade.
- **Cloud plan constraint**: CockroachDB Basic and Standard only run Regular releases (auto-upgraded on Basic, optional manual window on Standard); Innovation releases and LTS extended windows in Cloud apply only to Advanced/Mission Critical.

### `C-SPANN` Distributed Vector Index Mechanics

Introduced in `v25.2` (June 2025) and documented in CockroachDB's [Vector Indexes Reference](https://docs.cockroachlabs.com/docs/stable/vector-indexes) and [CREATE INDEX Reference](https://docs.cockroachlabs.com/docs/stable/create-index), `C-SPANN` adapts Microsoft's SPANN and SPFresh disk-based partitioning into CockroachDB's Raft range-sharded KV store:

- **Hierarchical k-means partition tree**: Vectors are grouped into disk-backed partitions stored in ordinary CockroachDB KV ranges (splitting, merging, and rebalancing with Raft). No central coordinator is required, and no multi-GB in-memory HNSW graph must be rebuilt when a SQL pod scales from zero.
- **Prefix-column multi-tenancy**: `CREATE VECTOR INDEX ON items (tenant_id, embedding)` partitions the k-means hierarchy by leading prefix columns (`prefix spans: [/1 - /1]` in `EXPLAIN`). Every prefix column must be constrained with exact equality (`=`) or `IN (...)`; range predicates such as `category_id >= 200` bypass the vector index.
- **Distance operators & opclasses**:
  - `vector_l2_ops` (default): L2 Euclidean distance (`<->`)
  - `vector_cosine_ops`: Cosine distance (`<=>`) — preferred for normalized text/code embeddings and RAG
  - `vector_ip_ops`: Negative inner product (`<#>`)
  - Unsupported today: `vector_l1_ops`, `bit_hamming_ops`, and `bit_jaccard_ops`.
- **Tunable recall/latency knobs**:
  - `vector_search_beam_size` (session variable, default `32`): partitions explored per tree level at query time.
  - `min_partition_size` (default `16`, range `1..1024`) and `max_partition_size` (default `128`, must be `>= 4 * min_partition_size`, max `4096`): larger partitions reduce split/merge write overhead and improve recall per beam at the cost of higher per-partition scan CPU.
  - `build_beam_size` (default `8`): Cockroach Labs advises leaving this unchanged and tuning `vector_search_beam_size` instead.

### `SpiceDB` on CockroachDB vs. PostgreSQL

Per AuthZed's [SpiceDB Datastores Documentation](https://authzed.com/docs/spicedb/concepts/datastores):

- **Clock-skew & `fully_consistent` caveat**: On CockroachDB, `fully_consistent` selects a revision via `cluster_logical_timestamp()`, which can diverge across nodes by up to `max_offset` (default `500ms`). Consequently, `fully_consistent` does **not** guarantee read-after-write consistency on CockroachDB; callers must pass a `ZedToken` with `at_least_as_fresh`.
- **New Enemy mitigation (`--datastore-tx-overlap-strategy`)**:
  - `static` (default): serializes all writes onto a single overlap key (safest, lowest write throughput).
  - `prefix`: overlaps only writes sharing an object prefix (e.g., `tenant1/user` and `tenant2/user` commit concurrently) — strong fit for multi-tenant `Super`/`Fleet` isolation.
  - `request`: overlaps only writes sharing the `io.spicedb.requestoverlapkey` header (requests without the header behave as `insecure`).
  - `insecure`: no write overlap (highest throughput, vulnerable to New Enemy anomalies).
- **Garbage collection & Relationship Integrity**: Default CockroachDB GC TTLs (`1.25h` Serverless, `4h` Dedicated) can be shorter than SpiceDB's watch/snapshot window; operators must align `gc.ttlseconds` (e.g., `ALTER ZONE default CONFIGURE ZONE USING gc.ttlseconds = 90000;`). CockroachDB is also the only SpiceDB datastore supporting **Relationship Integrity** (`--datastore-relationship-integrity-enabled`), signing each relationship row with a 256-bit HMAC key (requires initializing a clean datastore; schema changes remain unsigned).

## Trade-Offs, Failure Modes & Comparison vs. `PostgreSQL` + `pgvector`

| Dimension                         | `CockroachDB` LTS (`v25.4+`/`v26.2+`) + `C-SPANN`                                                                                                     | `PostgreSQL` (`CloudNativePG`) + `pgvector`                                                   |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| **Scale-to-zero / RAM footprint** | Disk-backed partitions; no multi-GB HNSW RAM warm-up                                                                                                  | HNSW graph requires substantial `shared_buffers`/RAM to avoid disk thrash                     |
| **Multi-region & HA**             | Active-active Raft ranges, geo-partitioning, native PCR                                                                                               | Single primary + async/sync streaming replicas (manual or operator failover)                  |
| **Multi-tenant filtering**        | Exact-equality/`IN` prefix columns (`prefix spans`)                                                                                                   | Partial indexes or iterative post-filtering (`hnsw.iterative_scan`)                           |
| **Bulk ingest & backfill**        | `IMPORT INTO` unsupported with vector index; large batch `VECTOR` inserts degrade; backfill blocks table writes (requires `sql_safe_updates = false`) | `COPY` fast into unindexed table + `CREATE INDEX CONCURRENTLY` without blocking writes        |
| **Distance opclasses**            | L2, Cosine, IP (`l1`, binary Hamming/Jaccard unimplemented)                                                                                           | L2, Cosine, IP, L1, binary Hamming/Jaccard, `halfvec`/`sparsevec`                             |
| **`SpiceDB` consistency**         | Needs `--datastore-tx-overlap-strategy` + `ZedToken`; exclusive HMAC Relationship Integrity                                                           | Single-primary MVCC (`track_commit_timestamp = on`); `pg_dump`/`pg_restore` XID desync hazard |

### Key Failure Modes to Guard Against

1. **Write outage during live vector index backfill**: Adding `CREATE VECTOR INDEX` to an already-populated table requires `SET sql_safe_updates = false` and **blocks writes to the table during backfill**. Always create the vector index on an empty table before ingest, or stage into a new table and swap.
2. **Silent full-table vector scan on non-equality filters**: Querying a prefix-indexed table with range predicates (`tenant_id >= ...`) or omitting a leading prefix column falls back to scanning all vectors. Verify `prefix spans` via `EXPLAIN` in CI query checks.
3. **Batched vector insert stalls**: CockroachDB explicitly warns that large batched `VECTOR` inserts cause performance degradation; ingestion workers should use small/single-row concurrent inserts rather than multi-thousand-row `INSERT` batches.
4. **Innovation release EOL trap**: Deploying `.1` or `.3` Innovation tracks forces an upgrade within 180 days with zero Assistance buffer.

## Benchmarks, Performance & Cross-Platform Implications

- **Tree depth & query latency**: Cockroach Labs reports that `C-SPANN` requires `3` tree levels for `1M` vectors and `5` levels for `10B` vectors, targeting low tens of milliseconds on distributed disk-backed clusters (the official `156,541`-row, 512-dim CLIP example executes in `14ms` total / `13ms` execution locally).
- **Wasm, Android & Client Implications**: Because CockroachDB speaks the PostgreSQL wire protocol (`pgx`, `tokio-postgres`, `psycopg`), `Super` backend services and `id` hosted workers reuse standard Postgres clients and `pgvector` SQL syntax (`<->`, `<=>`, `<#>`), while `id` Android/Launchpad and Wasm clients never connect directly to CockroachDB—they talk to `Super`/`Fleet` HTTP/gRPC gateways and carry opaque `ZedToken` strings for read-after-write authorization checks.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Super`**: Use `PostgreSQL` (`CloudNativePG`) + `pgvector` on single-region homelab clusters where `halfvec`/binary quantization, `COPY` bulk loads, and zero-blocking `CONCURRENTLY` index builds matter; adopt **`CockroachDB` LTS (`v26.2+` or `v26.4+` annual track)** with `C-SPANN` prefix columns `(tenant_id, embedding)` when `Super` spans multiple regions or requires scale-to-zero SQL pods without HNSW memory warm-up.
- **`Fleet` & `SpiceDB`**: Standardize multi-region `SpiceDB` on CockroachDB LTS with `--datastore-tx-overlap-strategy=prefix` (keyed by tenant/workspace prefix), aligned `gc.ttlseconds`, mandatory `ZedToken` (`at_least_as_fresh`) propagation from `Fleet` mutation endpoints, and HMAC Relationship Integrity enabled from day zero on fresh clusters.
- **`id` & `Launchpad`**: Keep `id` local-first clients (`id-store`, Android Launchpad, Wasm) decoupled from CockroachDB clock-skew semantics by surfacing opaque `ZedToken` freshness tokens in sync/capability APIs rather than assuming `fully_consistent` implies read-after-write.
- **`Roc`**: Pure `Roc` domain packages remain datastore-agnostic; if `Super` exposes embedding search to `Roc` platform hosts, normalize query predicates to exact-equality tenant prefixes so either `pgvector` or `C-SPANN` can back the host capability without SQL rewrite.

## Cross-Links

- Companion release analysis: [CockroachDB v25.2/v25.4 LTS & v26.1 (2025–2026)](cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)
- Newer release & Spanner comparison: [CockroachDB v26.2 LTS / v26.4 GA & Spanner Omni 2026 Refresh](cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh.md)
- Authorization layer context: [AuthZed SpiceDB, Materialize & OpenFGA AuthZEN 2026 Refresh](authzed-spicedb-materialize-and-openfga-authzen-2026-refresh.md)
- Homelab Postgres alternative: [CloudNativePG 1.30 with pgvector & LINSTOR on Talos Homelab](cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md)

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Release support windows (Regular 365d+180d, LTS 365d+365d, Innovation 180d only), `v26.4` annual `.4`-to-`.4` skip-level upgrade path (`~2×` migration finalization time), `feature.vector_index.enabled`, `sql_safe_updates = false` write-blocking backfill limitation, `USING cspann` / `hnsw` alias, `vector_l2_ops`/`vector_cosine_ops`/`vector_ip_ops`, unimplemented `l1`/bit ops, `vector_search_beam_size` (default `32`), `min_partition_size`/`max_partition_size` (`16`/`128`), `IMPORT INTO` and batch-insert caveats, and SpiceDB's CockroachDB `max_offset` (`500ms`) / `fully_consistent` / overlap strategies / HMAC Relationship Integrity behavior are verified directly from `docs.cockroachlabs.com` and `authzed.com/docs`.
- **Vendor Claims**: Cockroach Labs' `94%` index-size reduction via RaBitQ, `3`-level (`1M`) / `5`-level (`10B`) tree-depth latency claims, and "near-linear scaling" are vendor-published blog claims requiring empirical benchmarking on `Super` embedding distributions before production sizing.
- **Speculation**: Whether CockroachDB will remove write-blocking vector index backfills or add `vector_l1_ops`/binary quantization before `v27.4` is unannounced; treat both as hard constraints in `Super` schema migrations until verified in release notes.

## Primary Citations

- [CockroachDB Docs — Release Support Policy](https://docs.cockroachlabs.com/docs/releases/release-support-policy)
- [CockroachDB Docs — Releases Overview (`v26.2` LTS & `v26.4` GA)](https://docs.cockroachlabs.com/docs/releases)
- [CockroachDB Docs — Vector Indexes (`C-SPANN`, Prefix Columns, Tuning & Known Limitations)](https://docs.cockroachlabs.com/docs/stable/vector-indexes)
- [CockroachDB Docs — `CREATE INDEX` (`USING cspann` & `hnsw` Alias)](https://docs.cockroachlabs.com/docs/stable/create-index)
- [Cockroach Labs Blog — Real-Time Indexing for Billions of Vectors (`C-SPANN`)](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)
- [AuthZed Docs — SpiceDB Datastores (CockroachDB Overlap Strategies, Consistency & Relationship Integrity)](https://authzed.com/docs/spicedb/concepts/datastores)
