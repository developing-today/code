# XTDB `v2.0`–`v2.2.1` (2025–2026): Bitemporal SQL:2011, Apache Arrow ADBC & Flight SQL, PostgreSQL 17 Logical Mirroring, and Object-Storage LSM Architecture for `id`, `Fleet`, and `Super`

- **Catalog lane**: Databases, AuthZ & Infra (`research-library-lane4`)
- **Batch**: `research-library-lane4-b160-v1`
- **Researched**: 2026-12-28
- **Tracking references**: `Refs #20785`
- **Status**: Living research catalog entry (2025–2026 verified baseline)

## Executive Summary

Between its **`v2.0` launch on June 12, 2025** and **`v2.2.1` on November 26, 2026**, **XTDB** (developed by JUXT, **MPL-2.0**, ~3,100 GitHub stars) completed a ground-up architectural transition from a Datalog-first, local-index document store (XTDB v1 / formerly Crux) into a **cloud-native, bitemporal SQL:2011 database** built on **immutable Apache Arrow files in object storage (S3 / R2 / GCS)** and a transient ordered transaction log ([XTDB v2 Launch Blog](https://xtdb.com/blog/launching-xtdb-v2), [XTDB GitHub Releases](https://github.com/xtdb/xtdb/releases)).

Three 2026 milestones make XTDB `2.2.x` directly relevant to **`id`**, **`Fleet`**, **`Super`**, **`Atlas`**, and **Cloudflare R2 / Talos Kubernetes** workloads:

1. **Zero-migration bitemporal mirroring (`v2.2.0`, Oct 21, 2026)**: XTDB can attach to an existing **PostgreSQL 17+** cluster as a logical-replication failover-slot consumer or attach to **Kafka Connect** (plus a public `xtdb.api.tx` external-source SPI and standalone `xtdb.main ingest` nodes). Teams can keep Postgres or Kafka as the system of entry while gaining automatic `system_time` + `valid_time` audit trails and time-travel SQL without rewriting primary services.
2. **Arrow end-to-end via ADBC & Flight SQL (`v2.2.0`–`v2.2.1`)**: Because XTDB stores and processes data natively as Apache Arrow, exposing in-process **ADBC** (up to **3× faster** than pgwire in Clojure/JVM) and production-authenticated **Arrow Flight SQL** (`grpc://localhost:9832`) eliminates the Arrow → row-oriented pgwire → Polars/DuckDB/DataFrame serialization tax.
3. **Elected single-writer per database & 2.2.1 query/storage tuning (`v2.2.0`–`v2.2.1`)**: Moving from every-node log replay to Raft-inspired per-database leader election in the replica log unlocked **read-only federated secondary nodes**, cut 1M single-put Kafka document ingestion from **246.1 s to 22.8 s (~10.8×)** via pipelined appends, and dropped Kafka consumer-group / transactional-producer dependencies. In `v2.2.1`, hash semi/anti-joins and persistent JVM shared-arena mmaps delivered a **2.0× overall TPC-H SF1 hot speedup** (**Q22: ~60 s → ~1 s**), alongside an opt-in 2.3.0 temporal-cell historical layout (**2.6–8× faster** vertical point-in-time queries, **~25% smaller** historical files).

## 1. Architecture & Evolution (`v1` → `v2.0` → `v2.2.1`)

XTDB v1 stored EDN documents as EAV triples backed by local RocksDB/LMDB indexes on every node and required an infinite-retention transaction log (such as Kafka). XTDB v2 replaced both the query engine and storage topology ([XTDB Dev Diary #13](https://xtdb.com/blog/dev-diary-sep-24), [XTDB Homepage](https://xtdb.com/)):

- **Storage-compute separation**: Nodes no longer hold full local copies of the database. Each database consists of a **transient ordered log** (local log or Kafka / Event Hubs) and an **object store** (S3-compatible, GCS, Azure Blob, or local disk) holding a **distributed LSM trie of immutable Apache Arrow files**. Background compaction and garbage collection (`v2.2.0`) merge and reap superseded files.
- **Ubiquitous SQL:2011 bitemporality**: Every table tracks two independent time axes automatically without triggers or shadow history tables:
  - **`system_time`**: When the database recorded the fact (immutable audit / rollback queries).
  - **`valid_time`**: When the fact holds in the real world (retroactive corrections, late-arriving telemetry, future-scheduled effective dates).
- **Dynamic schema-on-read**: Nested, evolving, and polymorphic data is stored directly in Arrow union/struct vectors without upfront `ALTER TABLE` migrations or JSONB wrappers.

### Release Timeline (`2025–2026`, Verified from GitHub Releases)

| Release | Date | Key Verified Capabilities |
| :--- | :--- | :--- |
| **`v2.0.0`** | Jun 12, 2025 | Production launch of bitemporal SQL:2011 engine, Apache Arrow + object-storage LSM index, PostgreSQL wire protocol (`pgwire`), dynamic schema-on-read |
| **`v2.1.0`** | Dec 1, 2025 | **Multi-DB** (`ATTACH DATABASE` for cross-domain data-mesh joins over independent logs/object stores); `SNAPSHOT_TOKEN` / `AWAIT_TOKEN`; **OIDC authentication** (Keycloak, Auth0, Okta); OpenTelemetry OTLP query tracing; `EXPLAIN ANALYZE`; transaction metadata annotations; 10 language PG drivers |
| **`v2.1.1`** | Oct 21, 2026 | Dedicated rollback bridge release capable of reading `v2.2` log format so clusters can safely back out of `v2.2` if needed |
| **`v2.2.0`** | Oct 21, 2026 | **External sources** (PostgreSQL 17+ failover-slot logical replication, Kafka Connect, public `xtdb.api.tx` SPI, standalone `xtdb.main ingest` node); **Arrow ADBC & Flight SQL**; **per-database elected single-writer** with Raft-inspired replica-log election + pipelined appends + read-only secondary/federated nodes; **object-store LSM garbage collection**; **JDK 25 LTS** Docker baseline (JDK 21 min); default block flush tightened from **4 hours → 15 minutes**; Metabase, Grafana, Npgsql/EF Core compatibility; OpenTelemetry transaction tracing |
| **`v2.2.1`** | Nov 26, 2026 | **2.0× hot TPC-H SF1 speedup** (hash semi/anti-joins, correlated `EXISTS`/`IN`/`ANY`/`ALL` decorrelation, spilled join fixes; **Q22: ~60 s → ~1 s**); **opt-in 2.3.0 temporal-cell historical layout** (`XTDB_COMPACTOR_221_OPT_IN=true`, 6 h / 24 h time cells + RLE entity IDs); **production Flight SQL** (unified auth/roles `#5793`, DML via `cursor.execute` `#5861`, idle timeouts); **persistent shared-arena mmap** (`#6265`, **~1.4×** hot TPC-H speedup); disk spill for `MATERIALIZED` CTEs, `PERCENTILE_CONT`/`DISC`, and `COUNT(DISTINCT)` |

## 2. Benchmarks & Performance Characteristics (Vendor-Reported vs. Trade-Offs)

All figures below are reported by the XTDB engineering team in the [`v2.2.0-beta3`, `v2.2.0`, and `v2.2.1` GitHub release notes](https://github.com/xtdb/xtdb/releases) (vendor benchmarks; independent workload validation is still required before production sizing):

| Workload / Mechanism | Before | After (`v2.2.0` / `v2.2.1`) | Notes & Caveats |
| :--- | :--- | :--- | :--- |
| **1M single-put docs via Kafka replica log** (`batch=1`) | `246.1 s` | **`22.8 s`** (`~10.8×`) | Pipelined replica-log appends (`batch=1000` stays flat at `2.68 s → 2.70 s`); design partner's larger 1M Kafka docs went `264 s → 61 s` |
| **1M single-put live-index ingest** (`#6102`) | `66 s` (`15.2k tx/s`) | **`36 s`** (`27.8k tx/s`) | Direct writes into live index instead of copying commit relations |
| **Repeated single-row `INSERT` over pgwire** (`#6097`) | `861 µs/tx` | **`674 µs/tx`** | Cached planning environment; Arrow tx serialization reduced from 4–5 copies to 1 (`-32%` CPU, `-69%` byte copies) |
| **In-process ADBC vs. pgwire (Clojure)** | Baseline | **Up to `3×` faster** | Eliminates Arrow ↔ pgwire row-shredding round trip |
| **TPC-H SF1 (hot run, `2.2.0` → `2.2.1`)** | Baseline | **`2.0×` overall** (most queries `2–3×`; **Q22: ~60 s → ~1 s**) | Persistent shared-arena mmap alone gave `~1.4×`; Q5 & Q7 barely moved |
| **2.2.1 opt-in temporal-cell historical layout** | Entity-only weekly files | **Vertical point-in-time: `2.6–8×` faster; file size: `~25%` smaller** | **Explicit trade-off**: single entity's 2-week horizontal history is **`~3×` slower** |

## 3. Design Trade-Offs, Limits & Operational Failure Modes

1. **Single-threaded single-writer ceiling per database**: Even with `v2.2.0`'s leader election and pipelining, all writes to a single XTDB database are serialized through one leader node on a single logical thread. Horizontal write scaling requires partitioning across multiple databases (`Multi-DB`) until multi-partition secondary topics mature.
2. **Stateless pgwire transactions & `BEGIN` snapshot shift**: XTDB's pgwire connection model does not support arbitrary read-modify-write round trips inside an open multi-statement write transaction the way standard PostgreSQL does, and in `v2.2.0-rc2+` the read snapshot (`SNAPSHOT_TOKEN` / `current_timestamp`) is fixed at the **first query** after `BEGIN` rather than at `BEGIN` itself.
3. **No manual secondary indexes**: Queries rely on XTDB's Arrow LSM trie, metadata pruning, and vectorized scans rather than hand-tuned B-tree/GIN/GiST indexes. Point lookups on arbitrary unindexed attributes scan pruned Arrow pages rather than hitting a dedicated secondary index.
4. **Horizontal vs. vertical bitemporal layout trade-off (`v2.2.1`)**: Enabling `XTDB_COMPACTOR_221_OPT_IN=true` (6-hour or 24-hour time cells) dramatically speeds up "world state at timestamp $T$" queries (`2.6–8×`), at the cost of `~3×` slower single-entity multi-week history scans—and is a **one-way upgrade** that prevents rolling back to `2.2.0`.
5. **JVM / Netty & cache sizing operational hazards**:
   - Docker images moved to **JDK 25 LTS** in `v2.2.0`; in-process JDK 25 deployments require `-Dio.netty.noUnsafe=false` alongside `--add-opens`, otherwise Apache Arrow's off-heap allocator fails to initialize.
   - Because `v2.2.1` keeps shared arenas memory-mapped between queries, on remote object storage your **memory cache must be sized strictly smaller than your local disk cache**.
   - Postgres logical-replication sources require **PostgreSQL 17+** (for failover slots) and careful `max_slot_wal_keep_size` tuning against XTDB's 15-minute `indexer.flushDuration`, because XTDB only confirms slot LSNs once blocks flush to object storage.
6. **License boundary**: XTDB is **MPL-2.0** (file-level weak copyleft)—safe to run as a standalone database/service alongside MIT/Apache-2.0 projects without infectious copyleft, while any modified XTDB source files remain MPL-2.0.

## 4. Cross-Platform, Wasm, Android & Nix/Cloudflare Implications

- **JVM runtime boundary (not embedded Wasm/Android)**: XTDB is a Clojure/Kotlin/Java JVM server (JDK 21 min, JDK 25 LTS default). It cannot run embedded inside Android apps, Cloudflare Workers, or Wasm sandboxes; instead, edge/mobile clients (`id`, `Launchpad`, Android) talk to XTDB over **PostgreSQL wire protocol**, **Arrow Flight SQL (gRPC)**, or via a thin Rust/TypeScript API layer.
- **Cloudflare R2 & Nix/Talos fit**: Because XTDB `2.2` stores compacted Arrow blocks in S3-compatible object storage with background GC and zero-egress reads from Cloudflare R2 (or S3/GCS), it pairs cleanly with **Talos Linux Kubernetes** clusters (deploying separate `xtdb.main ingest` pods and stateless read-only query pods backed by R2 + Kafka/Redpanda or local WAL). Note also that XTDB's own example compose stack replaced MinIO with S3Proxy after MinIO's September 2026 image withdrawal.

## 5. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, `Fleet`, and `Atlas`

1. **Bitemporal audit shadow for `Fleet` & `Super` without replacing Postgres**: Using `v2.2.0`'s **PostgreSQL 17 failover-slot logical replication source**, `Fleet` or `Super` can mirror operational tables into XTDB on Talos + Cloudflare R2 to answer "what did the system believe about deployment/entitlement state $X$ at time $T$, including retroactive corrections?"—without migrating primary OLTP away from Postgres/CloudNativePG or CockroachDB.
2. **AuthZ / ReBAC historical compliance alongside SpiceDB / OpenFGA**: SpiceDB and OpenFGA excel at low-latency live permission checks (`CheckPermission`), whereas XTDB excels at **bitemporal decision auditability** ("why was principal $P$ allowed to access resource $R$ on Tuesday before a retroactive role revocation landed on Wednesday?"). Mirroring AuthZ tuple mutations or agentic workflow decisions into XTDB gives `id` and `Super` an auditable SQL:2011 ledger.
3. **Arrow Flight SQL / ADBC for `Atlas` & `id` analytics**: Rust/Python analytical pipelines in `Atlas` can ingest and query Arrow tables directly over Flight SQL (`grpc://localhost:9832`) without pgwire row-shredding overhead, complementing ClickHouse and Cloudflare Basin/Iceberg when **row-level bitemporal corrections** (not just append-only lakehouse snapshots) are required.
4. **Clear non-fit boundary**: Do **not** use XTDB as a high-concurrency, multi-shard primary OLTP store (single-writer ceiling per database) or as an embedded local-first store inside `id` / Android / ROC Arcade (JVM server footprint).

## 6. Related Catalog Entries & Queued Follow-Ups

### Cross-Linked Sibling Articles
- [Cloudflare R2 (2025–2027): Pricing Shift, 100 Gbps Bandwidth, Local Uploads, Data Catalog Billing & Nix Cache Economics](./cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md)
- [Apache Kafka `4.0`–`4.4` (2025–2026): KRaft-Only, KIP-932 Share Groups, KIP-1150 Diskless vs. Redpanda, AutoMQ & NATS JetStream](./apache-kafka-40-to-44-2025-2026-kraft-only-kip932-share-groups-kip1150-diskless-vs-redpanda-2622-automq-174-and-nats-jetstream-for-fleet-talos-and-r2-2026.md)
- [CockroachDB & Pebble (Sep 2026): Closed-Source Repo Transition, `v26.2.15` LTS, `v26.4.3`, and Exit-Path Audit](./cockroachdb-and-pebble-sep-2026-closed-source-repo-transition-v26215-lts-v2643-and-exit-path-audit-2026.md)
- [AuthZed SpiceDB Materialize and OpenFGA / AuthZEN (2026 Refresh)](./authzed-spicedb-materialize-and-openfga-authzen-2026-refresh.md)
- [Cloudflare Basin SQL & Basin Catalog GA (Late 2026): DataFusion, Iceberg REST Compaction vs. DuckLake, Lakekeeper & BigQuery](./cloudflare-basin-sql-and-basin-catalog-ga-late-2026-datafusion-iceberg-rest-compaction-pricing-and-limits-vs-ducklake-lakekeeper-and-bigquery-2026.md)
- [ClickHouse `25.8`–`26.12` (2025–2026): Iceberg, Vortex, QBit Vectors, Adaptive Codecs & SharedMergeTree FOSS Boundary](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md)

### Newly Queued Follow-Up Topics
- **SUSE Harvester HCI `v1.8`–`v1.9.1` (Nov 2026)**: Evaluate RKE2 `v1.36` + Longhorn `v1.12` (v2 data engine) + KubeVirt `v1.8` + LVM CSI GA as a bare-metal HCI peer to Talos + Cozystack/LINSTOR and XCP-ng.
- **JuiceFS vs. SeaweedFS / Garage / RustFS**: Evaluate POSIX-over-object-storage filesystems for Talos Kubernetes AI/build caches backed by Cloudflare R2.
- **FerretDB `v2.x` (PostgreSQL DocumentDB backend)**: Evaluate MongoDB-wire compatibility over CloudNativePG for document-oriented migrations.

## 7. Primary Sources & Citations

- [XTDB GitHub Releases (`v2.1.0`–`v2.2.1`, Dec 2025 – Nov 26, 2026)](https://github.com/xtdb/xtdb/releases)
- [Launching XTDB v2 — Time-Travel SQL Database to Simplify Compliance (Jun 12, 2025)](https://xtdb.com/blog/launching-xtdb-v2)
- [XTDB Development Diary #13 — v2 Storage & LSM Architecture (Sep 13, 2024)](https://xtdb.com/blog/dev-diary-sep-24)
- [XTDB Official Site (`MPL-2.0`, SQL:2011, Arrow + S3, FlightSQL)](https://xtdb.com/)
- [Columnar Current — Arrow ADBC & XTDB 2.2 Coverage (Dec 2026)](https://columnar.tech/current/)
