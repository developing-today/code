# PostgreSQL Analytical, BM25 Search & DiskANN Vector Extensions (2025–2026): `pg_duckdb 1.0–1.1.1`, `ParadeDB pg_search 0.28.1`, `Tiger Data pg_textsearch 1.6.1`, and `pgvectorscale` vs. Dedicated Engines (`pg_clickhouse`, `pg_lake`) for `fleet` and Talos

- **Status**: Living Research Reference (Verified December 2026)
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Primary Issue Reference**: Refs #20785
- **Scope**: Evaluating in-PostgreSQL analytical (`pg_duckdb`), BM25 full-text search (`ParadeDB pg_search`, `Tiger Data pg_textsearch`, `VectorChord-bm25`), and StreamingDiskANN vector (`pgvectorscale`) extensions against dedicated sidecar/lakehouse bridges (`pg_clickhouse`, `pg_lake`, standalone DuckLake) for `developing-today/code` workloads on CloudNativePG + Talos Linux + LINSTOR, GCP Cloud SQL, and Cloudflare R2.
- **Related Catalog Notes**:
  - [CloudNativePG 1.30 with `pgvector` and LINSTOR on Talos Homelab](./cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md)
  - [DuckDB 2.0 LTS, Quack Server Async I/O, and DuckLake 1.1 on Cloudflare R2](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md)
  - [PostgreSQL 18 to 19 (2025–2026): Async I/O, `REPACK CONCURRENTLY`, `WAIT FOR LSN`, `pg_plan_advice`, and OAuth 2.0](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md)
  - [Multigres 0.1, OrioleDB, and PgDog (2026) vs. CockroachDB and Spanner](./multigres-01-orioledb-and-pgdog-2026-vitess-style-postgres-sharding-undo-mvcc-vs-cockroachdb-and-spanner-for-fleet-and-super-2026.md)
  - [Neon Pageserver vs. CloudNativePG and LINSTOR on Talos and R2](./neon-pageserver-vs-cloudnativepg-and-linstor-for-branching-postgres-on-talos-and-r2-2026.md)
  - [Neon Serverless Postgres (2025–2026): Rust Pageserver, Paxos Safekeepers, and Databricks Lakebase](./neon-serverless-postgres-2025-2026-rust-pageserver-paxos-safekeeper-sharding-grpc-page-api-and-databricks-lakebase-2026.md)
  - [Rocicorp Zero v1.0 (June 2026): ZQL, `zero-cache`, and Postgres Sync](./rocicorp-zero-v10-june-2026-zql-zero-cache-server-authoritative-mutators-and-postgres-sync-vs-electricsql-powersync-2026.md)

## 1. Executive Summary

By late 2026, the "just use Postgres" extension ecosystem has consolidated sharply. Several 2024–2025 columnar and analytics experiments have been archived or absorbed (`pg_mooncake` stalled after Mooncake Labs joined Databricks in October 2025; `ParadeDB pg_analytics` was archived; `Hydra columnar` has been inactive since 2024), leaving a smaller, production-hardened core across three workload pillars:

1. **In-Postgres Analytics (`pg_duckdb 1.0–1.1.1`)**: Production-ready MIT-licensed DuckDB execution inside PostgreSQL, strongest when querying **Parquet/Iceberg/Delta files on object storage (such as Cloudflare R2)** rather than raw PostgreSQL heap tables. On raw heap tables, PostgreSQL's row-oriented scan layer bottlenecks DuckDB's vectorized engine; a ClickHouse vendor benchmark (October 30, 2026) showed `pg_duckdb 1.1.1` trailing plain PostgreSQL on simple heap scans and beating plain PostgreSQL primarily on high-cardinality aggregations (`~2.6x`) and distinct counts (`~3x`), while narrowing dramatically once data sits in Parquet.
2. **BM25 Full-Text Search (`ParadeDB pg_search 0.28.1` vs. `Tiger Data pg_textsearch 1.6.1`)**: Native PostgreSQL `ts_rank` lacks corpus-wide IDF and document-length normalization. Two active extensions fill the gap with sharply different trade-offs:
   - **`ParadeDB pg_search 0.28.1`** (Dec 15, 2026, Rust/Tantivy, **AGPL-3.0** community / commercial enterprise): Multi-column indexes per table, fuzzy/phrase/field-boosted queries, PostgreSQL 15–19 support, and `1.6–2x` faster index builds than `pg_textsearch` in Tiger Data's MS-MARCO benchmark — but AGPL-3.0 licensing and higher concurrency latency under heavy `pgbench` load.
   - **`Tiger Data pg_textsearch 1.6.1`** (Dec 5, 2026, native Postgres page storage, **PostgreSQL License**): Single text expression per index, smaller on-disk footprint, `2.3x` lower weighted p50 latency and `8.7x` higher 16-client `pgbench` TPS in Tiger Data's own MS-MARCO benchmark, and **first-party availability on Google Cloud SQL for PostgreSQL 17+**.
3. **High-Scale Vector Search (`pgvectorscale` + `pgvector`)**: Open-source **PostgreSQL License** extension by Tiger Data adding StreamingDiskANN on top of `pgvector`. Still pre-1.0 with active late-2026 commits, it eliminates the RAM ceiling of pure in-memory HNSW indexes — a major advantage on self-hosted **CloudNativePG on Talos Linux + LINSTOR NVMe**, especially because `pgvectorscale` is unavailable on AWS RDS/Aurora. Operational discipline remains mandatory: unthrottled HNSW/ANN index builds can OOM-kill primaries (`10+ GB` RAM, `pgvector#822`), and un-warmed index swaps cause prolonged p95 latency spikes.

For `developing-today/code`, the cleanest split is: keep OLTP + moderate BM25 (`pg_textsearch` for Cloud SQL / permissive licensing, or `pg_search` inside isolated internal services where AGPL-3.0 is acceptable) + StreamingDiskANN (`pgvectorscale`) inside CloudNativePG on Talos, and push heavy analytical scans to **Parquet/DuckLake on Cloudflare R2** queried either via `pg_duckdb` (for lightweight SQL joins with OLTP state) or standalone DuckDB 2.0 LTS / DuckLake 1.1 (for heavy batch analytics without competing for OLTP buffer pool and CPU).

## 2. Ecosystem Consolidation Matrix (Late 2026)

| Pillar                      | Extension / Engine                     | Latest Verified Version                                | License               | PG Compatibility                 | Managed Cloud Availability (Dec 2026)                            | Status                              |
| :-------------------------- | :------------------------------------- | :----------------------------------------------------- | :-------------------- | :------------------------------- | :--------------------------------------------------------------- | :---------------------------------- |
| Analytics (Embedded)        | `duckdb/pg_duckdb`                     | `v1.1.1` (Dec 2025; DuckDB `1.4.3`; `main` adds PG 19) | MIT                   | PG 14–18 (`main`: PG 19)         | Self-hosted CNPG, MotherDuck/Neon previews                       | Active (DuckDB `v2.x` experimental) |
| Analytics (External Bridge) | `pg_clickhouse`                        | `0.11` (Oct 2026 benchmark)                            | Apache-2.0            | PG 17+                           | Self-hosted + ClickHouse Cloud                                   | Active                              |
| Analytics (Discontinued)    | `pg_mooncake` / `pg_analytics` / Hydra | `v0.1.2` (Feb 2025) / archived / 2024                  | Various               | Legacy                           | None                                                             | Stalled / Archived                  |
| BM25 Search (Tantivy)       | `ParadeDB pg_search`                   | `0.28.1` (Dec 15, 2026)                                | AGPL-3.0 / Commercial | PG 15–19                         | Self-hosted CNPG, ParadeDB Cloud (Neon dropped Mar 2026)         | Active                              |
| BM25 Search (Native Pages)  | `Tiger Data pg_textsearch`             | `1.6.1` (Dec 5, 2026)                                  | PostgreSQL License    | PG 17+                           | **GCP Cloud SQL (PG 17+)**, Tiger Cloud, Azure HorizonDB preview | Active                              |
| BM25 Search (Legacy)        | `VectorChord-bm25`                     | `0.3.0` (Dec 15, 2025)                                 | AGPL-3.0 / Apache-2.0 | PG 14–18 (no PG 19)              | Self-hosted only                                                 | Stale                               |
| DiskANN Vector              | `Tiger Data pgvectorscale`             | Pre-1.0 (active Dec 2026 commits)                      | PostgreSQL License    | PG 15–18+ (on top of `pgvector`) | Self-hosted CNPG, Tiger Cloud (**not on AWS RDS/Aurora**)        | Active                              |

_Sources: [duckdb/pg_duckdb Releases](https://github.com/duckdb/pg_duckdb/releases), [ClickHouse Engineering (Oct 30, 2026)](https://clickhouse.com/resources/engineering/best-postgres-extensions-for-analytics-2026), [Vincent Schmalbach (Nov 17, 2026)](https://www.vincentschmalbach.com/how-to-get-bm25-relevance-ranking-in-postgresql-full-text-search-ts-rank-vs-bm25-extensions/), [Tiger Data Blog (Mar 31, 2026)](https://www.tigerdata.com/blog/pg-textsearch-bm25-full-text-search-postgres), [Miraheze Pgvectorscale (Dec 7, 2026)](https://ai.miraheze.org/wiki/Pgvectorscale)._

## 3. Deep Dive: `pg_duckdb 1.0–1.1.1` vs. Dedicated Analytical Engines

### 3.1 Release Trajectory & Production Hardening

`pg_duckdb` crossed its production milestone with **`v1.0.0`** on September 4, 2025 (MIT license, bundled DuckDB `1.3.2`), followed by **`v1.1.0`** (December 11, 2025) and **`v1.1.1`** (December 2025, bundled DuckDB `1.4.3`) ([`duckdb/pg_duckdb` Releases](https://github.com/duckdb/pg_duckdb/releases)). Unreleased `main` tracks PostgreSQL 19 support, while DuckDB `v2.x` integration remains marked experimental.

Key engineering milestones across `v1.0.0`–`v1.1.1`:

- **Execution & Packaging (`v1.0.0`)**: Parallel PostgreSQL heap scan conversion controlled by `duckdb.threads_for_postgres_scan` (`#762`), static linking of `libduckdb` (`#618`) to simplify custom CloudNativePG image builds, community extension support (`#647`), and transactional DDL (`#632`).
- **Security & Semantic Parity Fixes (`v1.1.0`)**: Closed a view privilege-escalation bypass (`#949`), aligned `ORDER BY col DESC` default `NULLS FIRST` semantics with PostgreSQL (`#935`), fixed a timezone assign-hook crash outside active transactions (`#981`), and normalized `VARCHAR[]` to `TEXT[]` array mapping (`#979`).

### 3.2 Type-System & Security Caveats

Even after `v1.1.1`, `pg_duckdb` is not a drop-in transparent accelerator for arbitrary PostgreSQL OLTP schemas:

- **Unsupported / Lossy Types**: PostgreSQL `ENUM` columns are unsupported; `jsonb` values return as plain `json`; wide `numeric` types require explicit lossy opt-in to double precision.
- **Role Boundary**: Execution requires superuser privileges unless the DBA explicitly grants `duckdb.postgres_role`. On multi-tenant CloudNativePG clusters, `duckdb.postgres_role` must be tightly scoped so analytical queries cannot bypass row-level security or read arbitrary local files.

### 3.3 Benchmark Reality: Heap Bottlenecks vs. Parquet on Object Storage

> **Benchmark Provenance Note (Vendor Benchmark)**: The figures below come from ClickHouse's own engineering benchmark published October 30, 2026 ([ClickHouse Engineering](https://clickhouse.com/resources/engineering/best-postgres-extensions-for-analytics-2026)), comparing `pg_duckdb 1.1.1` and `pg_clickhouse 0.11` on PostgreSQL 17 (4 vCPU, 4 GB RAM, 50M events / 7.6 GB heap + 5M users). Treat absolute ratios as vendor-authored and re-verify on target Talos NVMe hardware before committing to an architecture.

- **Raw PostgreSQL Heap Tables**: `pg_duckdb 1.1.1` was **slower than plain PostgreSQL** on simple filter/scan queries (Q1, Q2), roughly level on joins (Q3, Q6), and faster only on high-cardinality aggregations (`~2.6x`, Q4) and distinct counts (`~3x`, Q5). The bottleneck is PostgreSQL's row-oriented tuple scan and MVCC visibility conversion before vectors ever enter DuckDB.
- **Dedicated Columnar Engine (`pg_clickhouse 0.11`)**: Beat `pg_duckdb` on raw heap tables by `5x–72x` because ClickHouse stores data natively in columnar MergeTree parts.
- **Parquet Parity**: Once `pg_duckdb` queried **Parquet copies** instead of PostgreSQL heap tables, ClickHouse's lead shrank to at most `2x` with 3 query ties — confirming that `pg_duckdb`'s real sweet spot is **federating OLTP Postgres tables with Parquet/Iceberg/DuckLake files on Cloudflare R2**, not accelerating un-exported Postgres heap tables.

## 4. Deep Dive: BM25 Full-Text Search (`ParadeDB pg_search 0.28.1` vs. `Tiger Data pg_textsearch 1.6.1`)

Native PostgreSQL `tsvector` + GIN indexes compute per-document `ts_rank` without corpus-wide inverse document frequency (IDF) or document-length normalization, degrading relevance on heterogeneous corpora (catalog descriptions, issue trackers, docs search).

### 4.1 Architectural & Licensing Contrast

- **`ParadeDB pg_search 0.28.1`** (Dec 15, 2026; [Vincent Schmalbach, Nov 17, 2026](https://www.vincentschmalbach.com/how-to-get-bm25-relevance-ranking-in-postgresql-full-text-search-ts-rank-vs-bm25-extensions/)):
  - **Engine**: Embedded Rust/Tantivy inverted index integrated via PostgreSQL index access methods.
  - **Strengths**: Supports **multi-column indexes per table**, fuzzy matching, phrase queries, field-level boosting, and PostgreSQL 15–19. Faster parallel index builds via Tantivy's segmented I/O.
  - **Constraints**: **AGPL-3.0** community license (commercial license required for proprietary SaaS distribution without source disclosure). Managed-cloud reach shrank after Neon stopped offering `pg_search` to new projects in March 2026 (pivoting to `lakebase_text`); neither AWS RDS nor Supabase lists it.
- **`Tiger Data pg_textsearch 1.6.1`** (Dec 5, 2026; [Tiger Data Blog, Mar 31, 2026](https://www.tigerdata.com/blog/pg-textsearch-bm25-full-text-search-postgres)):
  - **Engine**: Native PostgreSQL page-based inverted index stored directly in shared buffers and WAL-logged like standard Postgres indexes.
  - **Strengths**: **PostgreSQL License** (permissive), compact on-disk index footprint, strong read-concurrency scaling through Postgres shared buffers, and **official availability on Google Cloud SQL for PostgreSQL 17+** (plus Tiger Cloud and Azure HorizonDB preview).
  - **Constraints**: Limited to a **single text expression per index** (multi-field search requires concatenating expressions or combining multiple indexes at query time) and fewer rich query DSL operators than Tantivy.
- **`TensorChord VectorChord-bm25 0.3.0`** (Dec 15, 2025): Stale relative to both leaders and lacks a PostgreSQL 19 build; not recommended for new greenfield deployments.

### 4.2 MS-MARCO Benchmark Breakdown

> **Benchmark Provenance Note (Vendor Benchmark)**: The numbers below are from Tiger Data's benchmark published March 31, 2026 ([Tiger Data Blog](https://www.tigerdata.com/blog/pg-textsearch-bm25-full-text-search-postgres)) on the MS-MARCO corpus (`138,364,158` documents, warm cache) comparing `pg_textsearch` against `ParadeDB v0.21.6` (note that `ParadeDB` has since shipped `0.28.1` by December 2026, so ParadeDB latency/throughput may have improved since `v0.21.6`).

| Metric (MS-MARCO, 138.36M docs, warm cache) | `Tiger Data pg_textsearch`    | `ParadeDB pg_search` (`v0.21.6`) | Observed Ratio / Caveat                                                               |
| :------------------------------------------ | :---------------------------- | :------------------------------- | :------------------------------------------------------------------------------------ |
| On-disk index size                          | `17 GB`                       | `23 GB`                          | `pg_textsearch` ~26% smaller                                                          |
| Parallel index build time                   | `17m 37s` (15 workers)        | **`8m 55s`** (14 workers)        | ParadeDB `1.6–2x` faster builds via Tantivy I/O                                       |
| Weighted p50 query latency                  | **`40.6 ms`**                 | `94.4 ms`                        | `2.3x` faster (`11.7x` on 1-lexeme: `5.11 ms` vs. `59.83 ms`; `1.1x` at 7–8+ lexemes) |
| 16-client `pgbench` throughput              | **`198.7 TPS`** (`81 ms` avg) | `22.8 TPS` (`701 ms` avg)        | `8.7x` higher throughput under concurrency (vendor test vs. older ParadeDB `0.21.6`)  |

## 5. Deep Dive: `pgvectorscale` (StreamingDiskANN) & Operational Guardrails

`pgvector` HNSW indexes deliver low-latency ANN search when the full graph fits inside RAM, but memory cost scales steeply past a few million 1536-dimensional embeddings. **`timescale/pgvectorscale`** (open-source **PostgreSQL License**, pre-1.0 with active late-2026 commits) layers **StreamingDiskANN** and statistical binary quantization (SBQ) on top of `pgvector` so large graphs live primarily on fast NVMe storage rather than RAM ([Miraheze `Pgvectorscale`, Dec 7, 2026](https://ai.miraheze.org/wiki/Pgvectorscale); [Tural Allahverdiyev, Jun 8, 2026](https://medium.com/@allahverdiyev.tural/postgres-won-the-complete-2026-guide-to-picking-a-vector-database-d13e73b9c6bf)).

- **Vendor Benchmark Claims**: Tiger Data benchmarks report up to `16x` lower p95 latency / higher throughput than Pinecone at 50M vectors (and `11.5x` vs. Qdrant in cited 50M-vector evaluations) when backed by fast NVMe storage. Treat these as vendor-authored figures; always measure recall@10 and p95 latency on your own embedding dimensionality and filter selectivity.
- **Self-Hosted Advantage on Talos + CloudNativePG**: `pgvectorscale` is **not available on AWS RDS or Aurora**, making CloudNativePG on Talos Linux backed by LINSTOR NVMe volumes a structural advantage for `developing-today/code` homelab and self-hosted deployments.
- **Mandatory Operational Guardrails (Independent Field Reports)**:
  1. **OOM Protection During Index Builds**: Uncapped HNSW / ANN builds can allocate `10+ GB` of RAM and OOM-kill PostgreSQL primaries (`pgvector#822`). Cap `maintenance_work_mem` explicitly per build session, isolate index creation onto read replicas or maintenance windows, and size Kubernetes pod `memory.limits` with headroom above `shared_buffers + maintenance_work_mem`.
  2. **Cold-Cache Index Swap Spikes**: Rebuilding or swapping a large DiskANN/HNSW index leaves OS page cache and `shared_buffers` cold, which field reports show can spike p95 query latency for **nearly an hour** until pages warm. Pre-warm newly built indexes (`pg_prewarm` or synthetic top-k warm-up probes) before cutting over traffic.

## 6. Architecture Recommendations for `developing-today/code`

| Workload in `developing-today/code`                                                                 | Recommended Stack                                                                                                        | Rationale & Guardrail                                                                                                                                                           |
| :-------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`fleet` / `launchpad` OLTP + Hybrid Full-Text Search (GCP Cloud SQL or Permissive Self-Hosted)**  | **PostgreSQL 17/18 + `Tiger Data pg_textsearch 1.6.1`**                                                                  | Permissive PostgreSQL License, native WAL/shared-buffer integration, and zero-friction parity between GCP Cloud SQL (PG 17+) and Talos CloudNativePG.                           |
| **Internal Rich Faceted/Fuzzy Search (e.g., Catalog / Docs Explorer where AGPL-3.0 is acceptable)** | **CloudNativePG + `ParadeDB pg_search 0.28.1`**                                                                          | Use only when multi-column field boosting, fuzzy matching, or phrase queries justify Tantivy and AGPL-3.0 compliance is verified (internal tooling or AGPL-compatible service). |
| **Semantic / Hybrid Retrieval (`>1M` embeddings on Talos Homelab)**                                 | **CloudNativePG + `pgvector` + `pgvectorscale` on LINSTOR NVMe**                                                         | Avoids standalone vector DB sprawl and HNSW RAM explosion; enforce `maintenance_work_mem` caps and post-build cache pre-warming.                                                |
| **Analytical Queries Over Historical Telemetry / Audit Logs**                                       | **Parquet / DuckLake 1.1 on Cloudflare R2 + `pg_duckdb 1.1.1` (ad-hoc OLTP joins) or Standalone DuckDB 2.0 LTS (batch)** | Never point `pg_duckdb` at raw multi-GB Postgres heap tables expecting OLAP miracles; export cold partitions to R2 Parquet first so OLTP primaries stay protected.              |

### Custom CloudNativePG Image Strategy on Talos Linux

CloudNativePG 1.26+ supports declarative extension images (`ImageVolume` / custom operand images). Rather than baking every extension into a single monolithic image, maintain two lean operand profiles:

1. **`cnpg-oltp-search-vector`**: PostgreSQL 18 + `pgvector` + `pgvectorscale` + `pg_textsearch` (all permissive PostgreSQL License; zero AGPL obligations).
2. **`cnpg-analytics-bridge`** (replica-only or dedicated analytics cluster): PostgreSQL 18 + `pg_duckdb 1.1.1` (statically linked `libduckdb`), with `duckdb.postgres_role` restricted to read-only analytics roles and R2 credentials injected via Kubernetes CSI secrets.

## 7. Open Questions & Follow-Up Verification

1. **Re-benchmark `ParadeDB pg_search 0.28.1` vs. `pg_textsearch 1.6.1`**: Tiger Data's March 2026 benchmark tested `ParadeDB v0.21.6`. Before selecting an engine for high-concurrency `fleet` search, run a reproducible 16-client `pgbench` comparison on Talos NVMe using current `0.28.1` vs. `1.6.1`.
2. **PostgreSQL 19 Extension Matrix**: Verify GA release timelines for `pg_duckdb` (currently PG 19 on `main` only), `pg_textsearch`, and `pgvectorscale` before upgrading CloudNativePG clusters from PostgreSQL 18 to 19.
3. **`pg_clickhouse` & `pg_lake` Iceberg-on-R2 Evaluation**: Queue a dedicated follow-up comparing `pg_clickhouse 0.11+` and Snowflake/Crunchy `pg_lake` against our DuckLake 1.1 + R2 reference architecture.

## 8. References

1. [`duckdb/pg_duckdb` Releases (`v1.0.0`, `v1.1.0`, `v1.1.1`)](https://github.com/duckdb/pg_duckdb/releases) — MIT license, DuckDB `1.3.2`/`1.4.3`, parallel scan (`#762`), view security fix (`#949`), `NULLS FIRST` parity (`#935`).
2. [ClickHouse Engineering — Best Postgres Extensions for Analytics in 2026 (Oct 30, 2026)](https://clickhouse.com/resources/engineering/best-postgres-extensions-for-analytics-2026) — Vendor benchmark of `pg_duckdb 1.1.1` vs. `pg_clickhouse 0.11` on heap tables vs. Parquet; status of `pg_mooncake`, `pg_analytics`, Hydra.
3. [Vincent Schmalbach — How to Get BM25 Relevance Ranking in PostgreSQL Full-Text Search (Nov 17, 2026)](https://www.vincentschmalbach.com/how-to-get-bm25-relevance-ranking-in-postgresql-full-text-search-ts-rank-vs-bm25-extensions/) — Independent comparison of `ParadeDB pg_search 0.28.1`, `Tiger Data pg_textsearch 1.6.1`, and `VectorChord-bm25 0.3.0`, licensing, and managed-cloud support matrix.
4. [Tiger Data Blog — `pg_textsearch`: BM25 Full-Text Search in Postgres (Mar 31, 2026)](https://www.tigerdata.com/blog/pg-textsearch-bm25-full-text-search-postgres) — Vendor MS-MARCO 138.36M-doc benchmark (`pg_textsearch` vs. `ParadeDB v0.21.6`) and native Postgres page storage architecture.
5. [Miraheze AI Wiki — `Pgvectorscale` (Dec 7, 2026)](https://ai.miraheze.org/wiki/Pgvectorscale) — StreamingDiskANN architecture, PostgreSQL License, and AWS RDS/Aurora availability notes.
6. [Tural Allahverdiyev — Postgres Won: The Complete 2026 Guide to Picking a Vector Database (Jun 8, 2026)](https://medium.com/@allahverdiyev.tural/postgres-won-the-complete-2026-guide-to-picking-a-vector-database-d13e73b9c6bf) — Operational field report on `pgvector`/`pgvectorscale`, HNSW build OOM (`pgvector#822`), and cold-cache index swap latency spikes.
