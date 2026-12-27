# Multigres v0.1, OrioleDB v1.10, and PgDog v0.1.69: PostgreSQL-Native Sharding & UNDO MVCC vs. CockroachDB and Spanner for `fleet` and `super` (2026)

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Batch**: `research-library-lane4-b088-v1`
- **Researched**: 2026-12-25
- **Status**: Active reference (grounded in Multigres `v0.1.0` Alpha + `multigres-operator` Dec 2026 rolling builds, OrioleDB `v1.10.3` / public beta, and PgDog `v0.1.69` / `v2026-12-17`)
- **Primary Sources**:
  - [Multigres GitHub Repository (`multigres/multigres`, Apache-2.0)](https://github.com/multigres/multigres)
  - [Multigres Releases (`v0.1.0` Alpha, May 29, 2026)](https://github.com/multigres/multigres/releases)
  - [Multigres Architecture Overview](https://multigres.com/docs/architecture)
  - [Multigres Operator Releases (`multigres/multigres-operator`)](https://github.com/multigres/multigres-operator/releases)
  - [Multigres Blog: How TLA+ Caught a Silent Data Divergence Bug in Postgres's `pg_rewind` (May 7, 2026)](https://multigres.com/blog/tla-pg-rewind)
  - [Supabase Developer Update — June 2026 (Discussion #46689)](https://github.com/orgs/supabase/discussions/46689)
  - [OrioleDB GitHub Repository (`orioledb/orioledb`, Apache-2.0 OR PostgreSQL)](https://github.com/orioledb/orioledb)
  - [OrioleDB Blog (`beta15`/`beta16`, Ordered Insertion & Benchmarks)](https://orioledb.com/blog)
  - [OrioleDB Issue #1496: PG18 Extension ABI Mismatch (`pg_search` SIGSEGV, Nov 2, 2026)](https://github.com/orioledb/orioledb/issues/1496)
  - [OrioleDB Public Beta Analysis & DBArena TPC-C Summary (Nov 1, 2026)](https://pulse.adyog.com/insights/orioledb-public-beta-postgres-cleanup-cost)
  - [PgDog GitHub Repository (`pgdogdev/pgdog`, AGPL-3.0 + EE)](https://github.com/pgdogdev/pgdog)
  - [PgDog Releases (`v0.1.69` / `v2026-12-17`)](https://github.com/pgdogdev/pgdog/releases)
  - [PgDog `CHANGELOG.md`](https://github.com/pgdogdev/pgdog/blob/main/CHANGELOG.md)

## Executive Summary

Following CockroachDB's September 2026 closed-source repository transition (see [CockroachDB & Pebble Exit-Path Audit](./cockroachdb-and-pebble-sep-2026-closed-source-repo-transition-v26215-lts-v2643-and-exit-path-audit-2026.md)), teams seeking open-source horizontal SQL scaling without abandoning PostgreSQL semantics converged around three distinct late-2026 architectural layers:

1. **Multigres (`v0.1.0` Alpha, Apache-2.0, Go)** — Supabase's Vitess-for-PostgreSQL operating system led by Vitess co-creator Sugu Sougoumarane. It introduces a full cell-and-shard control plane (`Multigateway`, `Multipooler`, `Multiorch`, `etcd` global/local `Toposerver`, integrated `pgBackRest`, and generalized consensus failover). **Verified caveat:** `v0.1.0` is alpha and **does not include sharding yet**; it currently ships the HA, pooling, backup, and Kubernetes operator foundation while `TableGroup` sharding remains under active development.
2. **OrioleDB (`v1.10.3`, dual-licensed `Apache-2.0 OR PostgreSQL` + patent grant, C)** — A pluggable PostgreSQL Table Access Method (`USING orioledb`) that replaces Heap with **UNDO-based MVCC**, 64-bit transaction IDs, lock-less in-memory page reads without buffer mapping, and copy-on-write checkpoints with compact row-level WAL. Now in **public beta** (announced at Supabase Select Oct 2026), it targets vertical scaling and `VACUUM`/bloat elimination, but is **not production-ready**, requires a pinned patched PostgreSQL build (`orioledb/postgres` via `.pgtags`), and carries third-party extension ABI caveats (`#1496`).
3. **PgDog (`v0.1.69` / `v2026-12-17`, AGPL-3.0 + Enterprise Edition, Rust/Tokio)** — A production-deployed connection pooler, L7 read/write load balancer, and transparent PostgreSQL sharder that runs in front of **unmodified upstream PostgreSQL** (including CloudNativePG on Talos, Cloud SQL, or RDS). It supports Postgres-native `HASH`/`LIST`/`RANGE` and schema sharding, automatic `COPY` splitting, 2PC cross-shard atomicity, logical-replication online resharding with crash-resume, GCP/AWS/Azure IAM and Vault/OpenBao dynamic credentials, and cross-shard aggregates/subqueries/recursive CTEs.

For `developing-today/code`, the immediate actionable choice is clear: **CloudNativePG `1.30` on Talos** remains the zero-drama single-cluster primary for homelab and `fleet`, **PgDog `v0.1.69`** is the only PostgreSQL-native sharding proxy ready to evaluate today for horizontal `fleet`/`super` growth without leaving upstream Postgres, **OrioleDB** is worth tracking for write-heavy/bloat-prone tables once it exits beta and stabilizes PG18 extension ABIs, and **Multigres** is the long-term open-source Vitess-for-Postgres bet to revisit once `TableGroup` sharding ships.

## Deep Dive 1: Multigres (`v0.1.0` Alpha) — Vitess Architecture for PostgreSQL

### Core Components & Cell × Shard Matrix

Multigres adapts the [Vitess](./vitess-23-to-25-mysql-84-sharded-window-pushdown-otel-and-ers-hardening-2026.md) control-plane model (`vtgate` / `vttablet` / `vtorc` / `topo`) directly to PostgreSQL without modifying the core Postgres engine for baseline HA:

- **`Multigateway`**: Stateless PostgreSQL wire-protocol proxy accepting client connections (SCRAM-SHA-256 + TLS) and routing queries over a single multiplexed mTLS gRPC channel to `Multipooler` instances. Routes reads to local-cell replicas and writes to the current primary (cross-cell if needed).
- **`Multipooler`**: Runs 1:1 alongside each PostgreSQL instance (typically in the same Kubernetes pod). Manages per-user connection pools, fair-share allocation, failover buffering, prepared statements, `COPY`, `LISTEN/NOTIFY`, query cancellation, and session pinning when session state requires affinity.
- **`Multiorch`**: Per-shard HA orchestrator (recommended one instance per availability cell for partition tolerance). Monitors replication health, repairs broken streams, and drives consensus-based primary promotion/demotion using either Raft-style majority quorums or **generalized consensus durability policies** (e.g., `AT_LEAST_2` or cross-cell acknowledgment requirements).
- **`Global Toposerver` & `Local Toposerver` (`etcd`)**: The global store tracks cells, databases, and backup locations; per-cell local stores track `Multigateway`/`Multipooler` registrations so a partitioned cell can keep serving non-stale traffic independently.
- **Lifecycle-Integrated Backups (`pgBackRest`)**: Backups are first-class cluster primitives used for replica bootstrap, with S3/IRSA support, distributed lease locking, retention policies, OpenTelemetry tracing, Grafana metrics, and `Multiadmin` (`multiadmin-web`) inspection.
- **Planned Sharding Model (`TableGroup`)**: Every Multigres database starts in an unsharded `default:0-inf` `TableGroup`. Hot tables can later be migrated into sharded `TableGroup`s using hexadecimal keyspace ranges (e.g., `tg1:0-8`, `tg1:8-inf`) while preserving a single-database illusion to applications.

### Verified Finding: TLA+ `pg_rewind` Silent Data Divergence Bug (May 2026)

During Multigres HA verification, Mats Kindahl's team modeled PostgreSQL streaming replication and `pg_rewind` in **TLA+** ([Multigres Blog, May 7, 2026](https://multigres.com/blog/tla-pg-rewind)) and uncovered a subtle silent data-divergence bug in upstream `pg_rewind`:

1. Three nodes (`S1`, `S2`, `S3`) start on timeline `TLI 1` with synchronous replication (`1` standby ack).
2. `S1` crashes; `S2` promotes to `TLI 2`, writes WAL record `W1` locally (unacknowledged), and crashes before streaming `W1` to any peer.
3. `S3` has no knowledge of `S2`'s promotion and independently promotes from the same `TLI 1` switch LSN to `TLI 2`.
4. When `S2` later recovers and runs `pg_rewind` against `S3`, both timeline history files share the exact same parent `TLI`, new `TLI 2`, and switch LSN. Both `findCommonAncestorTimeline` and the same-TLI shortcut conclude no rewind is needed, leaving `S2` with phantom unacknowledged writes (`W1`) that never existed on `S3`.

**Proposed upstream fix**: Embed a **UUIDv7** in each timeline history entry so `findCommonAncestorTimeline` and the same-TLI shortcut distinguish independent promotions even when `TLI` number and switch LSN collide. This is a high-signal operational lesson for _any_ PostgreSQL HA stack (including CloudNativePG and Patroni), not just Multigres.

### Current Maturity & Explicit Caveats (Dec 2026)

- **Verified from `v0.1.0` release notes**: Sharding is **not included yet**, the Kubernetes CR API (`multigres-operator`, rolling builds updated Dec 15, 2026 with Sigstore attestations and StorageClass preflight guards) is **not stable**, performance benchmarks are still in progress, and `v0.1.0` is **not production-ready**.

## Deep Dive 2: OrioleDB (`v1.10.3`) — UNDO MVCC & Lock-Less Storage for PostgreSQL

### Architecture: Solving PostgreSQL's "Wicked Problems"

OrioleDB implements PostgreSQL's pluggable **Table Access Method** (`CREATE TABLE ... USING orioledb;`, loaded via `shared_preload_libraries = 'orioledb.so'`) to address four structural bottlenecks of PostgreSQL Heap:

- **UNDO-Based MVCC & Page Merging**: Instead of leaving dead tuple versions in heap pages (which causes table/index bloat and autovacuum I/O storms), OrioleDB evicts old row versions into an **undo log** organized as undo chains and automatically merges underfilled pages. Dedicated `VACUUM` is eliminated for most OrioleDB tables.
- **64-Bit Transaction IDs**: Replaces 32-bit XIDs with 64-bit transaction identifiers by default, eliminating transaction-ID wraparound freezes and emergency `VACUUM FREEZE` outages.
- **No Buffer Mapping & Lock-Less Page Reads**: In-memory B-tree pages maintain direct pointers to storage pages, removing PostgreSQL's shared-buffer hash-table lookup and avoiding atomic operations on read paths. Late-2026 work (`beta15`/`beta16` and Dec 2026 `main`) added **ordered insertion batching** (vendor-reported `2x` throughput boost at 64+ clients) and **AIO sequential leaf read-ahead**.
- **Copy-on-Write Checkpoints & Row-Level WAL**: COW checkpoints maintain a structurally consistent on-disk snapshot at every instant (reducing SSD write amplification) and emit compact **row-level WAL** supporting parallel apply—designed as the foundation for future Raft-based active-active multimaster.

### Benchmarks: Verified Facts vs. Vendor Claims

- **Vendor-reported benchmarks (Supabase DBArena, Oct–Nov 2026; TPC-C-derived, not audited official TPC-C)**:
  - On an 8XL instance (32 vCPU / 128 GiB RAM) with a **larger-than-memory** dataset, Supabase reported `~1.8x` throughput vs. Heap (`113,850` tpm) and `~46%` higher throughput per dollar on Small.
  - When datasets **fit in memory**, the gap narrowed to `~13%` (Large) and `~29%` (8XL)—and **standard Heap outperformed OrioleDB on Small in-memory instances**.
  - Earlier `beta7` vendor benchmarks (Dec 2024, 64-core `c7g.metal`, 20 GB shared buffers) reported `2.3x` (100 warehouses, WAL-insertion bound) and `5.5x` (500 warehouses, buffer-mapping bound).
- **Important analytical caveat**: Supabase's DBArena tests do not isolate dead-tuple/`VACUUM` avoidance from index-organized storage, lock-free reads, or lighter checkpoints; real workloads must be benchmarked directly.

### Failure Modes, Operational Constraints & ABI Risks

- **Patched PostgreSQL Fork Required**: OrioleDB cannot load onto vanilla upstream PostgreSQL. Building from source requires `orioledb/postgres` checked out at the exact commit pinned in `.pgtags` (for PG 16, 17, or 18); the Makefile aborts on any mismatch.
- **Extension ABI Mismatches**: Issue [`#1496`](https://github.com/orioledb/orioledb/issues/1496) (Nov 2, 2026) documented a PG18 ABI mismatch causing `pg_search` `SIGSEGV`, and `pgvector` HNSW indexes currently run through an experimental bridge with no guaranteed speedup.
- **Collation Restrictions**: Only `C`, `POSIX`, `ICU`, or PG17+ `builtin` (`C.UTF-8`) collations are supported (no glibc OS locales).
- **Beta Status**: Explicitly **not recommended for production**; on Supabase Cloud public beta it carries no SLA and cannot be retrofitted onto an existing Heap project.

## Deep Dive 3: PgDog (`v0.1.69` / `v2026-12-17`) — Rust Proxy Sharding for Unmodified Postgres

### Architecture & Sharding Mechanics

Written in Rust (`Tokio` + `bytes`, 88.3% Rust, PGO-compiled Linux releases), PgDog sits as a stateless/config-driven L7 proxy in front of **stock PostgreSQL** instances, embedding PostgreSQL's native SQL parser (`pg_raw_parse`):

- **Connection Pooling & L7 Load Balancing**: Transaction and session pooling with `SET` / startup-parameter tracking, automatic abandoned-transaction rollback, `prepared_statements_limit = 5,000` default (preventing leaks from drivers like `tokio-postgres`), automatic read/write splitting (`SELECT` → replicas, DML/DDL and read-write transactions → primary, `BEGIN READ ONLY` → replicas), label-based replica routing, and configurable LSN replica-lag waiting (`fail` or `wait`).
- **PostgreSQL-Compatible Sharding Functions**:
  - **Partition-based (`HASH`, `LIST`, `RANGE`)**: Uses functions taken directly from PostgreSQL source code so shard placement matches `PARTITION BY` and `postgres_fdw`.
  - **Schema-based**: Routes queries referencing `<schema>.<table>` or `SET LOCAL search_path` directly to a pinned shard—ideal for multi-tenant SaaS or per-workspace isolation.
- **Cross-Shard Execution & Atomicity**:
  - Direct-to-shard queries hit one shard with minimal overhead; unsharded or multi-key queries fan out and merge results in memory (`count`, `min`, `max`, `sum`, `avg`, `stddev`, `variance`, `DISTINCT`, `COUNT(DISTINCT)`, `ORDER BY` over aggregates/`CASE`, recursive subqueries, and naive iterative cross-shard recursive CTEs landed Dec 24, 2026).
  - **Automatic `COPY` splitting** (text/CSV/binary) routes bulk ingest rows to target shards on the fly; multi-tuple `INSERT`s group per-shard tuples; single-row shard-key `UPDATE`s rewrite into `SELECT` + `INSERT` + `DELETE`.
  - **Two-Phase Commit (2PC)**: Wraps multi-shard writes in `PREPARE TRANSACTION` / `COMMIT PREPARED` with automatic Phase I rollback / Phase II commit recovery (bypassed for direct-to-shard writes).
  - **Online Zero-Downtime Resharding**: 5-step logical-replication workflow (`schema-sync` → parallel `data-sync` with replication-origin crash resume `#2175` → atomic `MAINTENANCE ON` / `RELOAD` / `MAINTENANCE OFF` cutover across PgDog pods with **no `etcd` or ZooKeeper** required).
- **Enterprise Auth & Observability**: SCRAM-SHA-256, AWS RDS IAM, Azure Workload Identity, **GCP IAM (`#2207`, Dec 22, 2026)**, HashiCorp Vault dynamic and static database roles (compatible with **OpenBao**), client-to-PgDog mTLS with URI SAN parsing, and OpenTelemetry (including cumulative temporality for GCP) + OpenMetrics.

### Trade-Offs & Failure Modes

- **No Built-In HA Orchestration**: PgDog detects promotions via `lsn_check_delay` and reroutes traffic, but does **not** promote standbys—it must pair with CloudNativePG, Patroni, RDS, or Cloud SQL.
- **2PC Blocking & SQL Boundaries**: Cross-shard 2PC can leave prepared transactions holding locks if a coordinator crashes mid-phase-2 until recovery completes; cross-shard `HAVING` and complex cross-shard joins remain partial or unsupported.
- **Licensing (`AGPL-3.0`)**: Completely free for internal/self-hosted production use (including private internal modifications), but offering PgDog itself as a public hosted DBaaS triggers AGPL source-disclosure or requires the commercial Enterprise Edition.

## Architectural Comparison Matrix (Late 2026)

| Dimension                           | Multigres `v0.1.0`                      | OrioleDB `v1.10.3`                              | PgDog `v0.1.69`                                   | CockroachDB `v26.x`                     | Google Spanner                         |
| :---------------------------------- | :-------------------------------------- | :---------------------------------------------- | :------------------------------------------------ | :-------------------------------------- | :------------------------------------- |
| **Core Mechanism**                  | Vitess-style PG control plane + proxy   | PG Table Access Method (UNDO MVCC)              | Rust L7 pooler + SQL shard router                 | Distributed Raft KV + PG wire SQL       | Paxos + TrueTime managed global SQL    |
| **License**                         | Apache-2.0                              | Apache-2.0 OR PostgreSQL (+ patent grant)       | AGPL-3.0 (+ EE)                                   | BSL / Closed-source repo (Sep 2026)     | Proprietary GCP managed                |
| **Upstream PG Compatibility**       | Unmodified PG (optional 2-phase sync)   | Patched PG fork pinned in `.pgtags`             | Unmodified upstream PG (14–18)                    | PG wire-compatible (partial extensions) | PG interface (subset of PG extensions) |
| **Horizontal Sharding**             | Planned (`TableGroup`; **not in v0.1**) | Single-node vertical (multimaster planned)      | Production (`HASH`/`LIST`/`RANGE`/schema + 2PC)   | Mature automatic range splitting        | Mature automatic splits                |
| **HA / Failover**                   | Built-in `Multiorch` consensus          | Standard PG replication (hardened in beta15/16) | External (CloudNativePG / Patroni / Cloud SQL)    | Built-in Raft consensus                 | Built-in multi-region Paxos            |
| **Production Readiness (Dec 2026)** | Alpha (experimentation only)            | Public beta (not for production)                | Production-ready (selected features experimental) | Production-mature                       | Production-mature                      |

## Cross-Platform, Wasm & Android Implications

- **Client Drivers & Edge/Workers**: Because Multigres, OrioleDB, and PgDog all speak standard **PostgreSQL wire protocol** (SCRAM-SHA-256 + TLS), existing Rust (`sqlx`, `tokio-postgres`), Roc/Zig FFI, Android (via API gateway), and **Cloudflare Workers Hyperdrive** clients connect without proprietary SDK lock-in.
- **Edge Pooling Synergy**: For `launchpad` on Cloudflare Workers, pairing **Cloudflare Hyperdrive** with PgDog (or Multigres `Multigateway`) avoids per-isolate connection exhaustion while keeping `prepared_statements_limit` bounded.

## Concrete Relevance to `developing-today/code` (`fleet`, `super`, `launchpad`, `id`)

- **`fleet` & Homelab (Talos + CloudNativePG)**:
  - Keep **CloudNativePG `1.30`** ([CloudNativePG 1.28–1.30](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)) as the baseline single-cluster PostgreSQL operator on Talos.
  - Evaluate **PgDog `v0.1.69`** as the connection pooler + L7 read/write splitter + OpenBao (`vault_dynamic`) credential broker in front of CloudNativePG—gaining a zero-rewrite path to schema-based or hash-based horizontal sharding if `fleet` telemetry or `super` multi-tenant workloads outgrow one primary.
  - Track the **Multigres TLA+ `pg_rewind` UUIDv7 fix** upstream in PostgreSQL/CloudNativePG to guard against silent divergence during rapid double-failover events.
- **`super` & CockroachDB Exit-Path Optionality**:
  - Alongside [YugabyteDB 2025.2/2026.1](./yugabytedb-2025-2-lts-and-2026-1-sts-ysql-docdb-ybhnsw-bfs-vectors-and-xcluster-dr-2026.md), **PgDog + CloudNativePG** provides a strictly open-source, upstream-Postgres sharding exit path from CockroachDB without giving up PG extensions (`pgvector`, `pg_trgm`).
  - Re-evaluate **Multigres** once `TableGroup` sharding and a stable `v1beta1` operator CRD ship (expected 2027), and **OrioleDB** once it reaches GA and resolves PG18 extension ABI stability.
- **`id` & `launchpad`**:
  - Lightweight per-tenant or local-first SQLite state still fits **Litestream `v0.5` + R2 / Cloudflare D1 / Turso** ([Litestream v0.5 & Supabase/Turso](./litestream-05-ltx-vfs-read-replicas-and-supabase-turso-acquisition-vs-cloudflare-d1-for-id-launchpad-and-fleet-2026.md)) better than sharded Postgres; reserve PgDog/Multigres for central `fleet`/`super` control-plane and high-throughput multi-tenant relational stores.

## Related Catalog Articles

- [CockroachDB & Pebble Sep 2026 Closed-Source Transition & Exit-Path Audit](./cockroachdb-and-pebble-sep-2026-closed-source-repo-transition-v26215-lts-v2643-and-exit-path-audit-2026.md)
- [CloudNativePG 1.28–1.30: Lease Failover, Extensions & DatabaseRole CRD](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
- [Vitess 23–25: MySQL 8.4 Sharded Window Pushdown, OTel & ERS Hardening](./vitess-23-to-25-mysql-84-sharded-window-pushdown-otel-and-ers-hardening-2026.md)
- [Litestream v0.5 (LTX/VFS) & Supabase's Turso Acquisition vs. Cloudflare D1](./litestream-05-ltx-vfs-read-replicas-and-supabase-turso-acquisition-vs-cloudflare-d1-for-id-launchpad-and-fleet-2026.md)
- [YugabyteDB 2025.2 LTS & 2026.1 STS: YSQL, DocDB, Vectors & xCluster DR](./yugabytedb-2025-2-lts-and-2026-1-sts-ysql-docdb-ybhnsw-bfs-vectors-and-xcluster-dr-2026.md)
