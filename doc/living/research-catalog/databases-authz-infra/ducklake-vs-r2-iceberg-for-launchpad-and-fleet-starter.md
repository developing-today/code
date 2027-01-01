# DuckLake `1.1` vs. Cloudflare R2 Data Catalog (Iceberg) Decision Guide for `launchpad` & `fleet`

- **Slug**: `ducklake-vs-r2-iceberg-for-launchpad-and-fleet-starter`
- **Category**: Open Table Formats & Analytical Storage
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Parent Article**: [DuckLake `1.0`–`1.1` vs. Apache Iceberg v3 (2026)](./ducklake-10-sql-catalog-vs-apache-iceberg-v3-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Choosing between **DuckLake `1.1`** (SQL-catalog lakehouse over Parquet on R2/S3, shipped with DuckDB 2.0 on October 21, 2026) and **Cloudflare R2 Data Catalog + R2 SQL** (managed Apache Iceberg REST catalog built directly into R2 buckets) comes down to **who queries the tables** and **commit frequency** ([What's New in DuckLake 1.1](https://ducklake.select/2026/10/21/ducklake-11/), [R2 Data Catalog Pricing](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-data-catalog-pricing-announced/), [R2 SQL Pricing](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-sql-pricing-announced/)).

- **Choose DuckLake `1.1`** (PostgreSQL or SQLite catalog + R2 Parquet) for **internal Fleet/homelab analytics, CI telemetry, and frequent small commits**: default 10-row **Data Inlining** absorbs micro-inserts/deletes directly into the SQL catalog with zero small-file churn and zero per-million catalog-operation fees, while DuckLake `1.1` delivers `27×–102×` faster PostgreSQL catalog operations, `VARIANT` inlining in Postgres (`BYTEA`) and SQLite (`BLOB`), and Iceberg-compatible epoch partition transforms ([DuckLake 1.1](https://ducklake.select/2026/10/21/ducklake-11/), [Data Inlining Docs](https://ducklake.select/docs/stable/duckdb/advanced_features/data_inlining)).
- **Choose Cloudflare R2 Data Catalog (Apache Iceberg) + R2 SQL** for **multi-engine interoperability** (Spark, Trino, Snowflake, DuckDB, serverless R2 SQL) where external or edge consumers must query tables via standard Iceberg REST tokens without direct SQL catalog credentials.

## 2. Side-by-Side Decision Matrix

| Criterion                                    | DuckLake `1.1` (Postgres / SQLite + R2 Parquet)                                                                                               | Cloudflare R2 Data Catalog (Apache Iceberg) + R2 SQL                                                                                                                                                                                      |
| -------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Metadata Store**                           | Standard SQL DB (DuckDB, PostgreSQL, SQLite, Quack)                                                                                           | Managed Iceberg REST catalog hosted inside R2 bucket                                                                                                                                                                                      |
| **Small-Write Handling**                     | **Data Inlining** enabled by default (`data_inlining_row_limit = 10`) for both inserts and deletes; flush via `ducklake_flush_inlined_data()` | Creates Iceberg snapshots + Parquet files per commit; relies on automatic compaction                                                                                                                                                      |
| **Multi-Table Atomic Tx**                    | Native SQL ACID transactions across multiple tables in one catalog commit                                                                     | Single-table Iceberg atomic commits (multi-table requires external coordination)                                                                                                                                                          |
| **Semi-Structured Data**                     | `VARIANT` inlining in DuckDB, PostgreSQL (`BYTEA`), and SQLite (`BLOB`) in v1.1 (top-level `VARIANT` only; see flush caveat)                  | Iceberg schema + Parquet types; broad ecosystem reader support                                                                                                                                                                            |
| **Published Pricing (above R2 storage/ops)** | **\$0** catalog-operation fees (self-hosted Postgres/SQLite)                                                                                  | **Catalog ops**: \$9.00 / 1M ops (1M/mo free); **Auto-compaction**: \$0.005/GB + \$2.00/1M objects (10 GB + 1M objects/mo free); **R2 SQL**: \$2.50/TB compressed scanned (10 MB min/query, 10 GB/mo free) _(billing notice >=30d prior)_ |
| **Engine Interoperability**                  | DuckDB 2.0 native (plus emerging DataFusion/dataframe integrations); requires SQL catalog access                                              | Any Iceberg-compatible engine (Spark, Snowflake, Trino, DuckDB, serverless R2 SQL)                                                                                                                                                        |
| **Iceberg Alignment**                        | v1.1 adds `epoch_year`/`epoch_month`/`epoch_day`/`epoch_hour` partition transforms & multi-snapshot Puffin delete files                       | Native Apache Iceberg format                                                                                                                                                                                                              |

## 3. DuckLake `1.1` Technical Mechanics & Benchmarks

### 3.1 What Changed in DuckLake `1.1` (Oct 21, 2026)

DuckLake `1.0` shipped in April 2026 (reaching `>1.5M` weekly downloads in mid-October 2026); `1.1` ships with DuckDB 2.0 and stays backward-compatible with `1.0` catalogs until opt-in migration via `ATTACH '...' AS lake (AUTOMATIC_MIGRATION true)` ([DuckLake 1.1](https://ducklake.select/2026/10/21/ducklake-11/)):

- **Catalog & schema upgrades (1.1 spec)**: Nested schemas (`lake.sales.europe.orders`), `"NULL"` column type (promotable later without rewriting Parquet), `VARIANT` inlining in PostgreSQL (`BYTEA`) and SQLite (`BLOB`), Iceberg-matching `epoch_*` partition transforms, multi-snapshot Puffin delete files (`write_deletion_vectors`), exact string min/max bounds (solving Parquet's 256-byte truncation so `min(str)`/`max(str)` answer from catalog), per-file `row_group_count` stored in catalog (eliminating extra object-storage footer reads), and `_ducklake_` prefixed internal inlining columns (`_ducklake_row_id`, `_ducklake_begin_snapshot`, `_ducklake_end_snapshot`) freeing user columns named `row_id`/`begin_snapshot`/`end_snapshot`.
- **Zero-migration upgrades**: `PARTITIONED BY` / `SORTED BY` and `WITH (...)` table options directly in `CREATE TABLE`, smarter file pruning (`OR` across columns, `IS NULL`, `STRUCT` fields, hash-join build-side pushdown), windowed compaction (`ducklake_merge_adjacent_files` with `newer_than`/`older_than`, `max_compacted_files`), and broader zero-copy `ducklake_add_data_files` (`FLOAT16`→`FLOAT`, `VARIANT`, `TIME_NS`, `TIMESTAMPTZ_NS`).

### 3.2 Primary Benchmarks (`1.0` on DuckDB `1.5.6` vs. `1.1` on DuckDB `2.0`)

Measured by the DuckLake team on an Apple M5 Pro (48 GB RAM, 8 threads, local PostgreSQL 17, median of 3 fresh-process runs) ([DuckLake 1.1](https://ducklake.select/2026/10/21/ducklake-11/)):

| Operation                                  | Catalog    | DuckLake `1.0` | DuckLake `1.1` | Speedup |
| ------------------------------------------ | ---------- | -------------- | -------------- | ------- |
| Attach + `SHOW ALL TABLES` (10,000 tables) | DuckDB     | `3.7 s`        | `0.52 s`       | `7×`    |
| Attach + `SHOW ALL TABLES` (10,000 tables) | PostgreSQL | `21.8 s`       | `0.82 s`       | `27×`   |
| Attach + query table (3,000 `STRUCT` cols) | DuckDB     | `4.2 s`        | `0.14 s`       | `29×`   |
| Commit 100,000 inlined rows                | DuckDB     | `4.6 s`        | `0.10 s`       | `46×`   |
| Commit 100,000 inlined rows                | PostgreSQL | `12.8 s`       | `0.13 s`       | `102×`  |
| Create 5,000 tables in one transaction     | PostgreSQL | `117 s`        | `1.5 s`        | `80×`   |

## 4. Trade-Offs, Cost Traps & Failure Modes

- **DuckLake `VARIANT` flush pitfall**: DuckDB cannot write nested `STRUCT(v VARIANT)` or `VARIANT[]` to Parquet—so flushing inlined rows, running `CHECKPOINT`, or exceeding `data_inlining_row_limit` fails on those nested types. Keep `VARIANT` as a **top-level column** (which can hold nested objects/arrays) ([Data Inlining Docs](https://ducklake.select/docs/stable/duckdb/advanced_features/data_inlining)).
- **DuckLake `auto_compact = false` surprise**: Setting `auto_compact = false` causes `ducklake_flush_inlined_data` and `CHECKPOINT` to **skip** that table even when explicitly named; conversely, `auto_compact = true` does not auto-flush after writes—it only marks the table eligible when maintenance runs ([Data Inlining Docs](https://ducklake.select/docs/stable/duckdb/advanced_features/data_inlining)).
- **R2 SQL 10 MB minimum query increment**: At \$2.50/TB compressed scanned, R2 SQL is cheap for large analytical scans, but every query bills a **10 MB minimum**—making high-frequency small dashboard/point queries disproportionately expensive compared to DuckLake's SQL catalog or D1/SQLite ([R2 SQL Pricing](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-sql-pricing-announced/)).
- **R2 Data Catalog high-frequency commit cost**: Streaming tiny commits directly into Iceberg multiplies both catalog operations (\$9.00 / 1M ops) and automatic compaction charges (\$2.00 / 1M objects + \$0.005/GB); batching writes or buffering in DuckLake/R2 Parquet before publishing to Iceberg avoids small-object churn ([R2 Data Catalog Pricing](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-data-catalog-pricing-announced/)).

## 5. Cross-Platform, Wasm & Android Implications

- **Edge Workers & Browser Wasm**: Cloudflare Workers cannot hold persistent PostgreSQL TCP pools cleanly for ad-hoc DuckLake writes without Hyperdrive/HTTP bridges, whereas R2 Data Catalog + R2 SQL integrate natively with Cloudflare's control plane and serverless edge.
- **Mobile (`Launchpad` Android)**: Mobile clients should never connect directly to either PostgreSQL DuckLake catalogs or Iceberg REST write endpoints; instead, Launchpad uploads compact telemetry/diagnostic batches via authenticated `id`/Worker APIs into Fleet's ingestion pipeline.

## 6. Evidence Classification

### Verified Facts

- DuckLake `1.1` (Oct 21, 2026, DuckDB 2.0) adds nested schemas, `VARIANT` inlining in PostgreSQL (`BYTEA`) and SQLite (`BLOB`), `"NULL"` type, `epoch_*` partition transforms, multi-snapshot Puffin delete files, exact string min/max catalog stats, per-file `row_group_count`, `_ducklake_` prefixed internal columns, DDL `PARTITIONED BY`/`SORTED BY`/`WITH (...)`, windowed compaction, and `7×–102×` catalog speedups on the published Apple M5 Pro benchmark ([DuckLake 1.1](https://ducklake.select/2026/10/21/ducklake-11/)).
- DuckLake Data Inlining is enabled by default at `10` rows for both inserts and deletes, supports DuckDB/PostgreSQL/SQLite/Quack catalogs, flushes via `ducklake_flush_inlined_data()` (respecting sort order and `auto_compact = false`), and fails on flush/checkpoint if `VARIANT` is nested inside `STRUCT` or `LIST` ([Data Inlining Docs](https://ducklake.select/docs/stable/duckdb/advanced_features/data_inlining)).
- Cloudflare published pricing (May 28, 2026, with >=30 days notice before billing activation): **R2 Data Catalog** at \$9.00/M catalog ops (1M/mo free) and automatic compaction at \$0.005/GB + \$2.00/M objects (10 GB + 1M objects/mo free); **R2 SQL** at \$2.50/TB (\$0.0025/GB) compressed data scanned with 10 MB minimum billing increment per query and 10 GB/mo free ([R2 Data Catalog Pricing](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-data-catalog-pricing-announced/), [R2 SQL Pricing](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-sql-pricing-announced/)).

### Vendor / Project Claims

- Cloudflare positions R2 SQL at \$2.50/TB as half the cost of AWS Athena and less than half of Google BigQuery on-demand ([R2 SQL Pricing](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-sql-pricing-announced/)).
- The DuckDB team reports DuckLake as DuckDB's most downloaded lakehouse solution (`>1.5M` downloads Oct 12–18, 2026) ([DuckLake 1.1](https://ducklake.select/2026/10/21/ducklake-11/)).

### Speculation & Open Architecture Questions

- End-to-end latency and cost of a hybrid pattern—writing high-frequency Fleet CI/benchmark events into DuckLake `1.1` (Postgres + R2 Parquet with Data Inlining) and periodically exporting compacted Parquet snapshots to R2 Data Catalog Iceberg for external/edge R2 SQL queries—should be validated against actual Fleet event volume.

## 7. Primary Citations

1. [DuckLake Blog: What's New in DuckLake 1.1 (Oct 21, 2026)](https://ducklake.select/2026/10/21/ducklake-11/) — Full 1.1 spec & DuckDB 2.0 features, migration contract, and DuckDB/PostgreSQL 17 benchmarks.
2. [DuckLake Documentation (1.1 stable): Data Inlining](https://ducklake.select/docs/stable/duckdb/advanced_features/data_inlining) — Default 10-row threshold, insertion/deletion inlining schemas, `VARIANT` flush warning, `ducklake_flush_inlined_data`, and `auto_compact` semantics.
3. [Cloudflare Changelog: R2 Data Catalog pricing announced (May 28, 2026)](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-data-catalog-pricing-announced/) — Catalog ops (\$9/M) and compaction (\$0.005/GB + \$2/M objects) pricing and free tiers.
4. [Cloudflare Changelog: R2 SQL pricing announced (May 28, 2026)](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-sql-pricing-announced/) — \$2.50/TB compressed scanned pricing, 10 MB per-query minimum, and 10 GB/mo free tier.

## Supplemental: Relevance to `developing-today/code`

- **Fleet**: Default to **DuckLake `1.1` (homelab PostgreSQL 17 catalog + Cloudflare R2 Parquet)** for CI build timings, Nix binary-cache hit logs, and benchmark telemetry—exploiting 10-row+ Data Inlining and zero catalog-op fees, with scheduled `ducklake_merge_adjacent_files` windowed compaction.
- **Launchpad (Android) & `id`**: Route Launchpad/edge usage aggregates through hosted Cloudflare Workers into batched R2 Parquet; expose **R2 Data Catalog (Iceberg) + R2 SQL** only for public/multi-engine analytical datasets (e.g., anonymized ROC Arcade catalog telemetry or cross-account billing rollups) where external readers need Iceberg REST access without Postgres credentials.
- **Super & Roc**: Use DuckLake `1.1`'s `epoch_day`/`epoch_month` partition transforms from day one so Parquet files written by Fleet's DuckLake pipelines remain partition-layout compatible if later registered into R2 Data Catalog Iceberg tables.

## Living Roc Host ABI Cross-Reference

Launchpad and `fleet` analytical telemetry workloads paired with `id` world services under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `8e56d348149c`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
