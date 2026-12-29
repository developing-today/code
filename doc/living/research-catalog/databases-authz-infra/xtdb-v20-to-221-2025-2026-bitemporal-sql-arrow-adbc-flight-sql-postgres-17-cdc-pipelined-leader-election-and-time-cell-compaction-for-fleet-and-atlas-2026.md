# XTDB v2.0 to 2.2.1 (2025–2026): Bitemporal SQL:2011, Arrow ADBC/Flight SQL, PostgreSQL 17 CDC, Pipelined Leader Election, and Time-Cell Compaction for `Fleet` and `Atlas`

- **Category**: Databases, AuthZ & Infra — Bitemporal SQL, Object-Storage LSM Engines & Analytical/Transactional Storage
- **Status**: Living Research Note (`research-library-lane4`, `Refs #20785`)
- **Last Verified**: 2026-12-28
- **Primary Sources**:
  - [XTDB GitHub Releases (`v2.1.0` – `v2.2.1`)](https://github.com/xtdb/xtdb/releases) (Dec 2025 – Nov 26, 2026)
  - [Launching XTDB v2 — Time-Travel SQL Database to Simplify Compliance](https://xtdb.com/blog/launching-xtdb-v2) (June 12, 2025)
  - [Following the Leader: Leadership Election in XTDB 2.2](https://xtdb.com/blog/leadership-election) (September 17, 2026)
  - [FAUN.dev XTDB / Crux Licensing & Overview (2026)](https://faun.dev/toolbox/crux-vs-firestore/)

## Executive Summary

**XTDB v2** (built by JUXT, formerly Crux, licensed under **MPL-2.0** with no separate paid edition) is a ground-up rewrite of an immutable, **SQL:2011 bitemporal** database implemented in Clojure and Kotlin on the JVM (**JDK 25 LTS** in Docker images as of `2.2.0-beta3`; JDK 21 minimum). Every table automatically tracks both **system time** (transaction/audit timeline) and **valid time** (effective/business timeline) with Serializable isolation, stores its primary distributed LSM-tree temporal index as immutable **Apache Arrow** files on object storage (S3, GCS, Azure, or S3-compatible stores), and speaks both the **PostgreSQL wire protocol (`pgwire`)** and **Apache Arrow ADBC / Flight SQL** ([Launching XTDB v2](https://xtdb.com/blog/launching-xtdb-v2), [XTDB Releases](https://github.com/xtdb/xtdb/releases)).

Between **v2.0 (June 2025)** and **v2.2.1 (November 26, 2026)**, XTDB crossed four architectural thresholds that make it directly relevant to `developing-today/code` (`Fleet`, `Atlas`, `Launchpad`, and Cloudflare R2 / Garage object storage):

1. **Non-invasive adoption via External Sources (`2.2.0`, Oct 21, 2026)**: XTDB can now mirror an existing **PostgreSQL 17+** cluster over logical replication (using PG 17 failover slots) or consume **Kafka Connect** topics via `ATTACH DATABASE ... externalSource` and standalone ingest-only nodes (`xtdb.main ingest`), providing bitemporal audit and time-travel reporting without replacing Postgres as the primary OLTP store.
2. **End-to-end Apache Arrow via ADBC & Flight SQL (`2.2.0`–`2.2.1`)**: Eliminates row-shredding overhead (`Arrow -> pgwire -> DataFrame/DuckDB/Polars`), delivering up to **3x** faster in-process Clojure/Java queries over pgwire and full authenticated Flight SQL (`#5793`) compatible with Python `adbc-driver-flightsql` and Columnar's `dbc install flightsql`.
3. **Single-writer per-database leadership election & pipelined replica logs (`2.2.0`)**: Replaces all-node deterministic transaction re-execution with a per-database elected leader writing to a totally ordered replica log using XTDB's own Raft-inspired term fencing (dropping Kafka consumer-group and transactional-producer dependencies). Pipelined replica-log appends cut `1M` single-put Kafka documents from **`246.1 s` to `22.8 s`** (~10.8x faster; a design partner's production 1M larger-doc ingest fell from **`264 s` to `61 s`**), while unlocking read-only federated secondary nodes.
4. **Query & storage-layout maturation (`2.2.1`, Nov 26, 2026)**: Hash semi-joins/anti-joins and correlated subquery decorrelation made hot TPC-H SF1 **2.0x faster** overall (Q22 dropped from ~1 minute to ~1 second), persistent JVM shared-arena memory-mapping (`#6265`) added ~1.4x hot speedup, and an opt-in **2.3.0 time-cell historical layout** (`XTDB_COMPACTOR_221_OPT_IN=true`) sped vertical point-in-time queries **2.6–8x** while shrinking historical files by ~25% (explicitly trading ~3x slower single-entity 2-week horizontal history).

## Release Evolution & Verified Engineering Milestones (2025–2026)

| Release | Date | Headline Verified Changes |
| :--- | :--- | :--- |
| **v2.0.0** | 2025-06-12 | First stable v2 release: MPL-2.0, universal SQL:2011 bitemporal tables, dynamic schema-on-read, Apache Arrow LSM index on object storage, Postgres wire protocol ([Launch Blog](https://xtdb.com/blog/launching-xtdb-v2)). |
| **v2.1.0** | 2025-12-01 | **Multi-DB** (`ATTACH DATABASE` with separate log + object store for cross-domain data-mesh joins), `SNAPSHOT_TOKEN`/`AWAIT_TOKEN`, **OIDC authentication** (Keycloak/Auth0/Okta), OpenTelemetry query tracing, `EXPLAIN ANALYZE`, transaction metadata ([Releases](https://github.com/xtdb/xtdb/releases)). |
| **v2.1.1** | 2026-10-21 | Dedicated rollback stepping-stone release capable of reading `2.2.x` log records (`#6248`) while writing `2.1` format ([Releases](https://github.com/xtdb/xtdb/releases)). |
| **v2.2.0** | 2026-10-21 | **External Sources** (PostgreSQL 17+ failover slots, Kafka Connect, public `xtdb.api.tx` SPI, `xtdb.main ingest`), **Arrow ADBC & Flight SQL**, **single-writer per-DB Raft-inspired leader election** + pipelined replica-log appends (~10.8x single-put speedup), object-store LSM **garbage collection**, 15-minute default `indexer.flushDuration` (down from 4h), JDK 25 Docker base, Metabase/Grafana/Npgsql/EF Core `pg_catalog` & SQL compatibility ([Releases](https://github.com/xtdb/xtdb/releases), [Leader Election Blog](https://xtdb.com/blog/leadership-election)). |
| **v2.2.1** | 2026-11-26 | **2.0x hot TPC-H SF1** speedup (hash anti-joins/semi-joins, correlated `EXISTS`/`IN`/`ANY`/`ALL` decorrelation, batch key hashing; Q22 ~1m -> ~1s), **opt-in 6h/24h time-cell historical format** (`XTDB_COMPACTOR_221_OPT_IN=true`: 2.6–8x faster vertical scans, ~25% smaller files, ~3x slower horizontal single-entity scans), persistent JVM shared-arena mmap (`#6265`, ~1.4x hot speedup), production Flight SQL auth (`#5793`), disk-spilling `WITH ... AS MATERIALIZED` / `PERCENTILE_*` / `COUNT(DISTINCT ...)` ([Releases](https://github.com/xtdb/xtdb/releases)). |

## Architecture Deep Dive

### 1. Bitemporal SQL:2011 & Distributed Arrow LSM Storage

Unlike update-in-place relational databases that require triggers, shadow audit tables, or retention-bounded MVCC time travel (such as CockroachDB's GC-window `AS OF SYSTEM TIME`), XTDB treats every `UPDATE` and `DELETE` as an immutable append across two orthogonal time axes: `_system_from`/`_system_to` (when the database learned a fact) and `_valid_from`/`_valid_to` (when the fact was true in the business domain). All joins execute as repeatable microsecond-accurate `as-of` joins pinned by `SNAPSHOT_TOKEN` or `CLOCK_TIME`, and dynamic/nested document shapes are stored directly in columnar Arrow vectors without upfront `ALTER TABLE` migrations or JSONB boxing ([Launch Blog](https://xtdb.com/blog/launching-xtdb-v2)).

Compute nodes are stateless caches over two shared primitives per database: a **transaction/replica log** (local disk or Kafka-compatible log) and an **object store** (S3, GCS, Azure, or S3-compatible). The primary index is a distributed LSM tree using a temporal-heuristic trie over UUIDv4/entity IDs so point lookups remain fast while analytical scans prune irrelevant historical object-store files via metadata. In `2.2.0`, background **garbage collection** was added to reclaim superseded compacted LSM files, and `indexer.flushDuration` dropped from 4 hours to **15 minutes**, bounding log replay time, cross-deployment reader staleness, and upstream PostgreSQL WAL retention ([Releases](https://github.com/xtdb/xtdb/releases)).

### 2. Single-Writer Per-Database Leader Election & Pipelined Replica Log

Through XTDB 2.1, every node replayed and resolved every transaction deterministically. In `2.2.0`, each database elects at most one **leader** node that resolves source-log transactions once and writes resolved outcomes to a **replica log** followed by all other nodes (including **read-only secondary nodes** that never contend for leadership, enabling federated cross-cluster queries over shared object stores).

Crucially, during `2.2.0-rc0`/`rc1`, a design partner hit a hard blocker: Azure Event Hubs' standard tier does not support Kafka transactional producers, and Kafka consumer-group generation IDs reset to `1` when a group is dropped. In `2.2.0-beta2` onward, XTDB moved term fencing entirely into its own replica log: candidates append term-claim records to the totally ordered replica log, readers maintain a monotonic term high-water mark and discard stale terms, and leaders pipeline appends with per-term sequence numbers so any lost-in-flight gap voids the remainder of the term and triggers a clean re-election ([Leader Election Blog](https://xtdb.com/blog/leadership-election), [Releases](https://github.com/xtdb/xtdb/releases)).

**Verified upstream throughput measurements (from `2.2.0-beta3` / `2.2.0` release notes):**
- **1M single-put docs via Kafka replica log (batch size 1)**: `246.1 s` (awaiting each append) -> **`22.8 s`** (pipelined, ~10.8x speedup; batch size 1000 remained `2.68 s` vs. `2.70 s`).
- **Design partner production workload (1M larger docs off Kafka)**: `264 s` -> **`61 s`**.
- **Direct live-index writes (`#6102`)**: `1M` single-put transactions dropped from `66 s` (`15.2k tx/s`) to `36 s` (**`27.8k tx/s`**).
- **Repeated single-row `INSERT` over `pgwire` (`#6097`)**: `861 µs` -> **`674 µs`** per transaction.
- **Arrow transaction serialization (`#6115`)**: reduced from 4–5 copies to 1 copy (-32% serialization CPU, -69% byte-array copying).

### 3. The 2.2.1 Time-Cell Compaction Trade-Off (Horizontal vs. Vertical)

Historical bitemporal compaction faces a fundamental 2D layout trade-off between **horizontal queries** ("show entity X's full history across two weeks") and **vertical queries** ("show every entity as of Thursday at 14:00"). Pre-2.2.1 historical files were laid out purely by entity, forcing vertical point-in-time queries to scan an entire week's file. XTDB `2.2.1` introduces an opt-in format (`XTDB_COMPACTOR_221_OPT_IN=true`, planned as default in `2.3.0`) that partitions historical files into **6-hour or 24-hour time cells** laid out by entity within each cell, plus entity-ID run-length deduplication (~25% smaller historical files):
- **Vertical recent-window IoT benchmark**: **2.6–8x faster**.
- **Horizontal single-entity 2-week history**: **~3x slower** (1-hour cells made vertical even faster but penalized horizontal further, so upstream chose 6 hours as the balance point).

## Operational Failure Modes & Upgrade Caveats (Verified)

1. **Irreversible 2.2.1 compaction opt-in**: Once any node writes historical files with `XTDB_COMPACTOR_221_OPT_IN=true`, the database **cannot roll back to `2.2.0`** (`2.2.0` cannot read the new cell format). Rolling opt-in requires two restarts (disable compaction across all writing clusters first, then re-enable with the flag) ([Releases](https://github.com/xtdb/xtdb/releases)).
2. **PostgreSQL 17+ floor & WAL retention for External Sources**: The Postgres logical-replication source requires **PostgreSQL 17+** for failover slots, and confirms slots only after flushing a block to object storage (default every 15 minutes). Operators must size `max_slot_wal_keep_size` against the flush cadence, and note that decode errors (such as unchanged TOASTed columns or `pgoutput` parse failures) still halt ingestion even though lost connections retry with jittered backoff (`#5878`).
3. **JDK 25 Netty / Arrow `Unsafe` flag**: Running XTDB in-process on JDK 25 requires `-Dio.netty.noUnsafe=false` alongside existing `--add-opens` flags, or Apache Arrow's Netty allocator fails to initialize (`2.2.0-beta3` notes).
4. **Remote-storage mmap cache sizing (`#6265`)**: Keeping shared-arena files mapped between queries speeds hot TPC-H by ~1.4x, but pins backing files in the local disk cache—operators on remote object storage must size the memory cache strictly smaller than the local disk cache.
5. **Single-partition write ceiling**: Each database currently maps to a single-partition source/replica log; multi-partition horizontal write sharding for secondary databases remains on the roadmap.
6. **Non-Wasm / JVM footprint**: XTDB is a server/Kubernetes JVM engine (not an embeddable Rust/Wasm/Android edge library like SQLite/Turso/DuckDB). Client apps on Rust, Android, or Cloudflare Workers connect over `pgwire` or Arrow Flight SQL / gRPC.

## Comparison: XTDB v2.2.1 vs. CockroachDB, CloudNativePG, and DuckLake

| Dimension | XTDB v2.2.1 (Nov 2026) | CockroachDB (26.x) | CloudNativePG (PG 17/18) | DuckDB 2.0 / DuckLake 1.1 |
| :--- | :--- | :--- | :--- | :--- |
| **License** | **MPL-2.0** (full OSS, no paid tier) | Closed-source repo transition (Sep 2026) | Apache-2.0 (operator) + PostgreSQL | MIT |
| **Temporal Model** | Native SQL:2011 **bitemporal** (system + valid time) | Unitemporal (`AS OF SYSTEM TIME`, bounded by GC window) | Current-state OLTP (triggers/extensions needed for history) | Snapshot/time-travel lakehouse tables |
| **Storage & Compute** | Decoupled stateless compute + Arrow LSM on S3/GCS/R2 | Shared-nothing Raft ranges on local NVMe/block storage | Primary + streaming replicas on block/LINSTOR storage | Catalog DB + Parquet on S3/R2 |
| **Wire / Client APIs** | `pgwire` + **Arrow ADBC & Flight SQL** | `pgwire` | Native PostgreSQL (`pgwire`) | In-process library / Quack server / Arrow |
| **Write Scaling** | Single leader per DB (pipelined ~27.8k tx/s); multi-DB isolation | Multi-range distributed Raft across nodes | Single primary per cluster (logical/physical replicas) | Batch/OLAP appends via metadata catalog |
| **Best Fit in `developing-today/code`** | Bitemporal audit/compliance mirror off PG 17, Arrow analytics on R2/Garage | Multi-region strong OLTP (subject to license audit) | Primary OLTP on Talos + LINSTOR | Embedded/R2 analytical lakehouse queries |

## Relevance & Actionable Takeaways for `developing-today/code`

1. **Zero-migration bitemporal audit sidecar for `Fleet` & `Atlas` (CloudNativePG PG 17/18 + R2/Garage)**: Rather than replacing CloudNativePG ([CloudNativePG 1.28–1.30](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)) or hand-rolling audit triggers, `Fleet` or `Atlas` can attach an XTDB `2.2.1` secondary database to an existing PG 17/18 cluster via failover-slot logical replication, backing its immutable Arrow LSM files on [Cloudflare R2](./cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md) or self-hosted [Garage](./garage-v26-vs-rustfs-versitygw-and-cloudflare-r2-for-homelab-and-fleet-object-storage-2026.md).
2. **OSS licensing hedge after CockroachDB's Sep 2026 transition**: For audit-heavy and time-travel workloads where [CockroachDB's closed-source transition](./cockroachdb-and-pebble-sep-2026-closed-source-repo-transition-v26215-lts-v2643-and-exit-path-audit-2026.md) is a non-starter, XTDB v2's MPL-2.0 license and standard `pgwire` + Flight SQL interfaces offer a clean, lock-in-free open-source alternative.
3. **Arrow-native analytics alongside DuckDB/DuckLake**: XTDB `2.2.1`'s Flight SQL / ADBC server lets Python/Rust/DuckDB analytical jobs pull columnar Arrow batches directly out of bitemporal operational state without intermediate ETL or row-to-column conversion, complementing [DuckDB 2.0 & DuckLake 1.1](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md) and [Kafka 4.x / NATS JetStream](./apache-kafka-40-to-44-2025-2026-kraft-only-kip932-share-groups-kip1150-diskless-vs-redpanda-2622-automq-174-and-nats-jetstream-for-fleet-talos-and-r2-2026.md).

## Related Catalog Entries

- [CockroachDB & Pebble (Sep 2026) Closed-Source Repo Transition and Exit-Path Audit](./cockroachdb-and-pebble-sep-2026-closed-source-repo-transition-v26215-lts-v2643-and-exit-path-audit-2026.md)
- [CloudNativePG 1.28 to 1.30: Lease Failover, Image Catalog Extensions & DatabaseRole CRD](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
- [Apache Kafka 4.0 to 4.4 (KRaft-Only, Diskless KIP-1150) vs. Redpanda, AutoMQ, and NATS JetStream](./apache-kafka-40-to-44-2025-2026-kraft-only-kip932-share-groups-kip1150-diskless-vs-redpanda-2622-automq-174-and-nats-jetstream-for-fleet-talos-and-r2-2026.md)
- [Cloudflare R2 (2025–2027): Pricing Shift, 100 Gbps Bandwidth, Local Uploads & Nix Cache Economics](./cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md)
- [DuckDB 2.0 LTS, Quack Server & DuckLake 1.1 SQL Lakehouse on Cloudflare R2](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md)
- [Garage v2.6 vs. RustFS, VersityGW, and Cloudflare R2 for Homelab and Fleet Object Storage](./garage-v26-vs-rustfs-versitygw-and-cloudflare-r2-for-homelab-and-fleet-object-storage-2026.md)
