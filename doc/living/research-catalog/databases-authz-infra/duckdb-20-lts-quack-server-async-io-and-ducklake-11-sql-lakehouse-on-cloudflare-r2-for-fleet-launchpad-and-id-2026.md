# DuckDB `2.0` LTS (`Quack` Server, Async I/O, Shredded `VARIANT`) & DuckLake `1.1` (SQL Lakehouse on Cloudflare R2) for `Fleet`, `Launchpad`, and `id`

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Status**: Living research note (strictly additive)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [DuckDB Release Calendar (`1.4 LTS`, `1.5`, `2.0.0 LTS` Oct 21, 2026, `2.0.1 LTS` Nov 20, 2026)](https://duckdb.org/release_calendar.html)
  - [Announcing DuckDB `2.0.0` LTS "Cinnamon Teal" (Oct 21, 2026)](https://duckdb.org/2026/10/21/announcing-duckdb-200)
  - [A Preview of DuckDB `v2.0` (`Quack`, `CONNECT`, C API v2, Triggers, Storage v2.0)](https://duckdb.org/2026/08/17/duckdb-20-highlights)
  - [What's New in the Docs for `2.0`](https://duckdb.org/docs/2.0/whats_new_in_the_docs) and [Migrating to DuckDB `2.0`](https://duckdb.org/docs/2.0/operations_manual/migration)
  - [Gems of DuckDB `2.0.0` (Python Appender, Custom Partition Paths, GeoJSON)](https://duckdb.org/2026/10/26/gems-of-duckdb-200)
  - [DuckLake: SQL as a Lakehouse Format](https://ducklake.select/2025/05/27/ducklake-01/) and [What's New in DuckLake `1.1` (Oct 21, 2026)](https://ducklake.select/2026/10/21/ducklake-11/)
  - [Yeedu — What is DuckLake? Catalog Concurrency & Migration Guide (Dec 24, 2026)](https://yeedu.com/blog/what-is-ducklake-lakehouse-format-keeps-metadata-in-sql)

## 1. Executive Framing: Why DuckDB `2.0` LTS + DuckLake `1.1` Matter Now

Until late 2026, pairing embedded analytics with object storage (**Cloudflare R2**, GCS, S3, or homelab Garage/SeaweedFS) forced an awkward choice: run single-process DuckDB files (blocking concurrent writers), or stand up Apache Iceberg's JSON/Avro manifest tree and a REST catalog server (such as Cloudflare R2 Data Catalog / Iceberg) even for gigabyte-to-low-terabyte workloads.

On **October 21, 2026**, **DuckDB `2.0.0` LTS** ("Cinnamon Teal", supported through **October 22, 2027**, with `2.0.1` LTS released Nov 20, 2026) and **DuckLake `1.1`** shipped together and fundamentally changed both halves of that equation:

1. **DuckDB `2.0` LTS broke out of single-process confinement** via the native **`Quack`** client/server protocol (`duckdb -serve` / `duckdb -connect`, `CALL quack_serve(...)`, `CONNECT` / `DISCONNECT`), remote SQL pushdown (`#22914`) directly to PostgreSQL/MySQL, **Asynchronous I/O** for parallel object-storage reads, end-to-end **shredded `VARIANT`** columns, **Triggers**, **Storage Format v2.0** (version 69), an extensible **PEG SQL parser**, **ICU removal from core**, and **CLI Agent Mode** (cutting TPC-H agent output tokens by **59%**).
2. **DuckLake `1.1`** (MIT-licensed, IP held by the non-profit DuckDB Foundation; requires DuckDB `2.0.0+`) replaced Iceberg's file-based manifest labyrinth with **standard ACID SQL catalogs** (**PostgreSQL 12+**, **SQLite**, or **DuckDB**—now shareable across multiple network clients via **`Quack`**) over immutable **Parquet** data files on any blob store, adding **nested schemas**, **`VARIANT` inlining in PostgreSQL (`BYTEA`) and SQLite (`BLOB`)**, untyped **`NULL` columns**, **Iceberg-compatible `epoch_*` partition transforms**, **multi-snapshot Puffin delete files**, and **exact string min/max catalog stats**.

## 2. DuckDB `2.0` LTS Architectural Highlights & Migration Guardrails

| Capability                            | Verified `2.0` LTS Behavior                                                                                                                                                                                            | Operational / Migration Trade-Off                                                                                                                                                  |
| :------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`Quack` & `CONNECT`**               | Native client/server protocol (`CALL quack_serve(token = '...')`, `ATTACH 'quack:...'`, `CONNECT`, CLI `-serve`/`-connect`) + remote SQL pushdown to PostgreSQL/MySQL (`#22914`).                                      | Exposes DuckDB's MVCC to multi-tenant/long-running services; pair with a reverse proxy for TLS/AuthZ.                                                                              |
| **Asynchronous I/O**                  | Decouples background I/O (`async_threads`, `read-ahead`) from query execution for Parquet, CSV, and native storage.                                                                                                    | Dramatically improves `s3://` / Cloudflare R2 throughput by keeping multiple range requests in flight concurrently.                                                                |
| **Shredded `VARIANT`**                | Automatically detects common JSON/semi-structured shapes and shreds them end-to-end through native storage and Parquet (`variant_type`, `variant_keys`).                                                               | Eliminates text-JSON parse tax for event logs and telemetry payloads without rigid upfront schemas.                                                                                |
| **Storage Format `v2.0`**             | New default storage version **69** with lazy metadata loading, improved compression, and corruption validation.                                                                                                        | **Breaking for `< 2.0` readers**: files created by `2.0` cannot be opened by `1.5.6` unless `storage_compatibility_version` / `STORAGE_VERSION` is pinned during rolling upgrades. |
| **PEG Parser & Core Trim**            | Replaces PostgreSQL-derived parser with extensible PEG grammar; removes external ICU library from core (native timezone/calendar/collation in `icu` extension); disables single-arrow `x -> x + 1` lambdas by default. | Smaller, cleaner cross-platform/Wasm/Nix builds; legacy parser extension remains available as a migration escape hatch.                                                            |
| **C API v2 & Self-Hosted Extensions** | YAML-specified versioned C API (`#24702`, `#24135`, `#24435`) exposing filesystems and table functions + `CREATE EXTENSION REPOSITORY`.                                                                                | **C API v2 is not yet stable**—expect interface churn before locking Rust/Zig/Roc FFI against v2 symbols.                                                                          |
| **CLI Agent Mode**                    | Auto-detects coding agents (`-agent` / `-no-agent`): compact Markdown tables, explicit truncation notices, runaway guards, JSON errors, upfront cost estimates (**59%** fewer output tokens on TPC-H).                 | Directly improves reliability and token efficiency when AI agents inspect local/R2 telemetry tables.                                                                               |

## 3. DuckLake `1.0` → `1.1` Architecture & Concurrency Matrix

DuckLake separates a lakehouse into three clean layers: **compute** (DuckDB `2.0+`, DataFusion as of Jul 2026), **immutable open data files** (Parquet on Cloudflare R2, S3, GCS, Azure, NAS, or local disk), and **ACID SQL metadata catalog**.

### 3.1 Catalog Backend Trade-Offs (Verified from DuckLake Docs & Dec 2026 Analysis)

- **PostgreSQL 12+ (Recommended for Multi-Writer / Remote Services)**: Full concurrent ACID commits across multiple writers, plus DuckLake `1.1` **`VARIANT` inlining (`BYTEA`)** so small streaming inserts land directly in Postgres instead of creating tiny Parquet files on R2.
- **DuckDB File + `Quack` Server**: A bare local DuckDB catalog file permits only a single attached process unless all others attach read-only; serving that DuckDB catalog over **`Quack`** removes the single-process bottleneck for multi-client teams without deploying Postgres.
- **SQLite**: Supports multiple local processes via lock-conflict retry (single writer at a time) plus `1.1` **`VARIANT` inlining (`BLOB`)**—ideal for single-node homelab/edge collectors, awkward for shared multi-node writes.
- **MySQL**: Possible in theory but **explicitly not recommended** due to known DuckDB MySQL connector issues.

### 3.2 Key DuckLake `1.1` Additions (Oct 21, 2026)

1. **Small-Write & Delete Efficiency**: `VARIANT` inlining into Postgres/SQLite plus **multi-snapshot Puffin delete files** (`CALL lake.set_option('write_deletion_vectors', true)`) keep streaming appends and point deletes fast without immediate Parquet rewrites, while preserving time travel (`AT` syntax with strict rejection of future timestamps beyond the transaction's initial snapshot).
2. **Iceberg Interoperability**: New **`epoch_year`, `epoch_month`, `epoch_day`, `epoch_hour`** partition transforms match Iceberg's Unix-epoch partition numbering, and **nested schemas** (`lake.sales.europe.orders`) mirror multi-level lakehouse namespaces.
3. **Catalog-Only String Min/Max**: Because Parquet truncates string stats (e.g., 256 bytes in DuckDB), DuckLake `1.1` records whether each bound is exact—answering `SELECT min(name), max(name)` straight from SQL metadata without scanning Parquet files.
4. **Hard Limits & Non-Goals**: DuckLake enforces **no constraints, primary/foreign keys, or secondary indexes**, requires **Parquet** (not `.duckdb` files) for the data layer, and migrating from Apache Iceberg must use `iceberg_to_ducklake()` or a CTAS rewrite rather than raw directory import.

## 4. Concrete Relevance to `Fleet`, `Launchpad`, `id`, and Cloudflare R2

- **DuckLake `1.1` on Cloudflare R2 vs. Cloudflare R2 Iceberg / Pipelines**:
  - Use **Cloudflare Pipelines + R2 Data Catalog (Iceberg)** when ingesting high-fanout Workers/Durable Objects edge streams directly into a multi-engine estate (Spark/Trino/ClickHouse/DuckDB) without managing a Postgres catalog.
  - Use **DuckDB `2.0` LTS (Async I/O) + DuckLake `1.1` over Cloudflare R2 + PostgreSQL (or `Quack`)** for `Fleet` / `Launchpad` / homelab operational analytics, build/CI telemetry, and structured `VARIANT` event tables where sub-second ACID metadata commits, small-batch inlining, zero Iceberg manifest bloat, and self-hosted simplicity win.
- **Nix & Cross-Platform Implications**: Removing external ICU from DuckDB `2.0` core simplifies hermetic Nix and Wasm builds, while `macOS x86_64` (`osx_amd64`) community extensions are now best-effort only. Pin `STORAGE_VERSION` explicitly if any older `1.5.x` reader shares a `.duckdb` file during upgrades.
- **`id` & Agent Workflows**: DuckDB `2.0` CLI **Agent Mode** (`-agent`) and offline Markdown docs (~5 MB) make DuckDB a first-class local inspection engine for `id` data exports, benchmark logs, and automated agent audits.

## 5. Related Catalog Notes

- [DuckLake vs. R2 Iceberg for `Launchpad` and `Fleet` (Starter)](./ducklake-vs-r2-iceberg-for-launchpad-and-fleet-starter.md)
- [Cloudflare Durable Objects SQLite and R2 Iceberg](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
- [Cloudflare Basin, Pipelines GA Iceberg Sinks, and `cf-cli`](./cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md)
- [SlateDB `0.12` to `0.18.1`: Object-Storage LSM-Tree, Writer Fencing, Compaction, and R2 Economics](./slatedb-012-to-0181-2026-object-storage-lsm-tree-writer-fencing-distributed-compaction-mirror-and-r2-economics-for-fleet-and-id-2026.md)
- [Turso `0.8.4` and Turso Cloud: MVCC `BEGIN CONCURRENT`, Native Encryption, and BYOK](./turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md)
- [Garage `v2.6` vs. RustFS, VersityGW, and Cloudflare R2 for Homelab and `Fleet` Object Storage](./garage-v26-vs-rustfs-versitygw-and-cloudflare-r2-for-homelab-and-fleet-object-storage-2026.md)
