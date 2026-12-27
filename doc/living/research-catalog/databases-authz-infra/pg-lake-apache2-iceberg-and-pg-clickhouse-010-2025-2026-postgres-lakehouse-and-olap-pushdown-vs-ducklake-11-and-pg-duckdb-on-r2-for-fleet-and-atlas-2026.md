# `pg_lake` (`v3.5.3`, Apache-2.0) & `pg_clickhouse` (`v0.10`–`v0.11.1`, Apache-2.0): PostgreSQL Iceberg Lakehouses & OLAP Pushdown vs. `DuckLake 1.1` and `pg_duckdb 1.1.1` on Cloudflare R2 for `Fleet` and `Atlas`

- **Status**: Living Research Entry (Producer-complete, statically audited)
- **Category**: Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Last Verified**: 2026-12-27
- **Related Issues**: `Refs #20785`
- **Companion Entries**:
  - [PostgreSQL Analytical, BM25 Search & DiskANN Vector Extensions (`pg_duckdb 1.1.1`, ParadeDB `0.28.1`, `pg_textsearch 1.6.1`, `pgvectorscale`)](./postgresql-analytics-search-vector-extensions-2025-2026-pg-duckdb-111-paradedb-0281-pg-textsearch-161-and-pgvectorscale-for-fleet-and-talos-2026.md)
  - [DuckDB 2.0 LTS, Quack Server Async I/O & DuckLake 1.1 SQL Lakehouse on Cloudflare R2](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md)
  - [DuckLake 1.0 SQL Catalog vs. Apache Iceberg v3](./ducklake-10-sql-catalog-vs-apache-iceberg-v3-2026.md)
  - [ClickHouse `25.8`–`26.12`: Iceberg, Vortex, QBit Vectors & SharedMergeTree FOSS Boundary](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md)
  - [Lakekeeper `0.15.3` & Apache Polaris `1.9.1` Iceberg REST Catalogs on R2/GCS vs. DuckLake](./lakekeeper-0153-rust-openfga-and-apache-polaris-191-2025-2026-iceberg-rest-catalogs-credential-vending-remote-signing-and-r2-gcs-vs-ducklake-for-fleet-and-atlas-2026.md)
  - [Cloudflare Durable Objects SQLite & R2 Iceberg](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
  - [PostgreSQL 18–19: Async I/O, `REPACK CONCURRENTLY`, `WAIT FOR LSN` & OAuth2](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md)

## Executive Summary

When teams running PostgreSQL on Talos/Kubernetes (`CloudNativePG`) or Cloudflare-adjacent infrastructure need columnar analytics or cold-tier object-storage offloading (R2/S3/GCS), the 2025–2026 ecosystem has crystallized into **four distinct architectural models**—two of which were open-sourced under **Apache-2.0** in late 2025 and matured rapidly across 2026:

1. **`Snowflake-Labs/pg_lake` (`v3.5.3`, Apache-2.0)**—open-sourced in November 2025 after Snowflake's June 2025 acquisition of Crunchy Data (formerly Crunchy Bridge for Analytics / Crunchy Data Warehouse)—turns PostgreSQL itself into an **Apache Iceberg catalog and transactional lakehouse** ([GitHub `Snowflake-Labs/pg_lake`](https://github.com/Snowflake-Labs/pg_lake); [Snowflake Engineering Blog, Nov 4, 2025](https://www.snowflake.com/en/blog/engineering/pg-lake-postgres-lakehouse-integration/); [PGEXT `pg_lake v3.5.3`](https://ext.pgsty.com/e/pg_lake/)). Crucially, unlike in-process `pg_duckdb`, `pg_lake` isolates vectorized DuckDB execution inside a **separate multi-threaded `pgduck_server` process** communicating over a local Postgres-wire Unix socket (`port 5332`), enabling single-transaction row movement between regular Postgres heap tables and `USING iceberg` tables on S3/R2/GCS.
2. **`ClickHouse/pg_clickhouse` (`v0.10`–`v0.11.1`, Apache-2.0)**—launched December 2025 as the official successor to `clickhouse_fdw`—takes the opposite approach: instead of running analytics inside or beside Postgres, it acts as a **pushdown Foreign Data Wrapper (FDW)** that rewrites aggregates, semi-joins, crypto/encoding functions, and array expressions for an external ClickHouse (`v23`–`26.9+`) cluster across PostgreSQL `14`–`19`, shipping official **CloudNativePG (`cnpg`) ImageVolume extensions** (`ghcr.io/ClickHouse/cnpg-pg_clickhouse`) ([GitHub `ClickHouse/pg_clickhouse`](https://github.com/clickHouse/pg_clickhouse); [`pg_clickhouse` Releases](https://github.com/ClickHouse/pg_clickhouse/releases)).
3. **Comparing Against `DuckLake 1.1` (Oct 2026) & `pg_duckdb 1.1.1`**: **`DuckLake 1.0–1.1`** (April / October 2026) keeps metadata in a standard SQL database (PostgreSQL, SQLite, or DuckDB) with plain Iceberg-compatible Parquet files and zero compaction overhead, while MotherDuck added direct **Cloudflare R2 Data Catalog** read/write (Jul 23, 2026) and DuckDB 2.0 / DuckLake 1.1 (Dec 10, 2026) ([DuckLake FAQ](https://ducklake.select/faq); [MotherDuck Release Notes](https://motherduck.com/docs/about-motherduck/release-notes/)).

## Architectural Comparison Matrix

| Dimension                   | `pg_lake` (`v3.5.3`, Snowflake-Labs)                                                                                      | `pg_clickhouse` (`v0.10`–`v0.11.1`, ClickHouse)                                                                  | `DuckLake 1.1` (DuckDB Labs)                                                                                       | `pg_duckdb 1.1.1`                                                           |
| :-------------------------- | :------------------------------------------------------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------- |
| **License**                 | **Apache-2.0**                                                                                                            | **Apache-2.0**                                                                                                   | **MIT** (spec & DuckDB extension)                                                                                  | **MIT**                                                                     |
| **Execution Topology**      | Postgres extensions + **separate `pgduck_server` sidecar** (Unix socket `5332`, DuckDB + `duckdb_pglake` + patched Avro)  | **Pushdown FDW** inside Postgres routing to an external ClickHouse cluster (`v23+`)                              | Client/server **DuckDB** (or Quack server) reading/writing Parquet with Postgres/SQLite/DuckDB as metadata catalog | **In-process** DuckDB inside Postgres backend workers                       |
| **Storage / Table Format**  | Native **`USING iceberg`** tables + S3/R2/GCS Parquet/CSV/JSON foreign tables; standard Iceberg metadata                  | External ClickHouse MergeTree / SharedMergeTree / Iceberg tables                                                 | Plain Iceberg-compatible Parquet on S3/R2/disk; SQL tables hold all catalog metadata                               | Postgres heap + DuckDB object-store scans / Iceberg reads                   |
| **Transactional Tiering**   | **Yes** — single Postgres ACID transaction moves rows from heap → `USING iceberg` (`DELETE ... RETURNING` → `INSERT`)     | No (cross-engine FDW; paired separately with PeerDB/ClickPipes or Sep 2026 `WalShadow` physical WAL replication) | Multi-table ACID transactions inside DuckLake catalog (not atomic with unrelated Postgres OLTP heap tables)        | Read-mostly analytics; limited transactional Iceberg writes                 |
| **CloudNativePG / K8s Fit** | Requires `shared_preload_libraries = 'pg_extension_base'` + **`pgduck_server` sidecar** (`--memory_limit`, `--cache_dir`) | **First-class CNPG Extension** (`ghcr.io/ClickHouse/cnpg-pg_clickhouse`) + external ClickHouse                   | Stateless DuckDB workers + existing CNPG Postgres as catalog                                                       | Single Postgres image, but shares backend memory pool                       |
| **Best Fit**                | Postgres-first teams wanting native Iceberg tiering + Spark/DuckDB/Snowflake interop without a separate OLAP cluster      | Teams already running ClickHouse wanting unmodified Postgres SQL BI/app access + ClickBench-class OLAP speed     | Lightweight R2/S3 lakehouse with zero catalog server or compaction ops                                             | Fast ad-hoc DuckDB acceleration directly on small/medium Postgres databases |

## 1. Deep Dive: `Snowflake-Labs/pg_lake` (`v3.5.3`, Apache-2.0)

### Two-Process Architecture & Memory Isolation

A major operational hazard of embedding a columnar engine directly inside PostgreSQL backends (`pg_duckdb`) is memory contention with `shared_buffers` and `work_mem` under concurrent connections. `pg_lake` explicitly splits the stack ([`pg_lake/CLAUDE.md`](https://github.com/Snowflake-Labs/pg_lake/blob/main/CLAUDE.md); [`pg_lake` README](https://github.com/Snowflake-Labs/pg_lake)):

- **PostgreSQL Side (`CREATE EXTENSION pg_lake CASCADE`)**: Installs `pg_extension_base` (loaded via `shared_preload_libraries`), `pg_map`, `pg_extension_updater`, `pg_lake_engine`, `pg_lake_iceberg`, `pg_lake_table`, and `pg_lake_copy`. Postgres owns query planning, ACID transaction boundaries, and Iceberg catalog metadata (`iceberg_tables`).
- **Vectorized Execution Side (`pgduck_server`)**: A standalone multi-threaded process speaking the Postgres wire protocol over `/tmp` port `5332` (up to `10,000` local clients), executing columnar work via DuckDB + `duckdb_pglake` + patched Apache Avro. Operators cap its memory independently (`--memory_limit`, defaulting to 80% of system RAM if unset!), configure local SSD caching (`--cache_dir`), and manage S3/R2/MinIO/GCS/Azure credentials via DuckDB's secrets manager (`CREATE SECRET ... TYPE S3, URL_STYLE 'path'`).

### Transactional Cold-Tier Archival & Lakehouse Interop

Because `USING iceberg` tables participate in standard PostgreSQL transactions, `pg_lake` enables atomic hot-to-cold tiering in one SQL statement ([`pg_lake` Docs](https://snowflake-labs.github.io/pg_lake/)):

- Move aging rows from OLTP heap tables into object-storage Iceberg tables (`WITH moved AS (DELETE FROM orders WHERE order_date < '2026-01-01' RETURNING *) INSERT INTO orders_history SELECT * FROM moved;`) with zero double-writes or lost rows.
- Background workers automatically compact small Iceberg files and expire old snapshots, while `pg_incremental` ingests newly arriving bucket files exactly once.
- Standard Iceberg metadata lets Spark, PyIceberg, DuckDB, and Snowflake query the same tables directly.

### Failure Modes & Build/Packaging Friction

- **Version Lockstep**: `pg_lake` SQL extensions and `pgduck_server` must remain on the exact same release (`v3.5.3` / SQL `3.5`) ([PGEXT `pg_lake`](https://ext.pgsty.com/e/pg_lake/)).
- **Heavy Source Build**: Building from source compiles DuckDB plus `vcpkg` Azure C++ SDK dependencies (`azure-identity-cpp`, `azure-storage-blobs-cpp`, `azure-storage-files-datalake-cpp`), making prebuilt Nix derivations or OCI images essential for `Fleet`/Talos ([`building-from-source.md`](https://github.com/Snowflake-Labs/pg_lake/blob/main/docs/building-from-source.md)).
- **Default Memory Overcommit**: Leaving `pgduck_server --memory_limit` at its 80% default alongside a tuned Postgres `shared_buffers` on the same Talos/K8s pod will trigger OOMKills under analytical spikes—always set explicit pod/sidecar memory budgets.

## 2. Deep Dive: `ClickHouse/pg_clickhouse` (`v0.10`–`v0.11.1`, Apache-2.0)

### Pushdown-First FDW Architecture

Released in December 2025 (`v0.1.0`) and rapidly iterated through `v0.10`–`v0.11.1` (Sep–Nov 2026), [`pg_clickhouse`](https://github.com/clickHouse/pg_clickhouse) lets existing Postgres SQL clients query ClickHouse tables (e.g., placed in a separate schema and switched via `search_path`) without rewriting application SQL ([ClickHouse Launch Blog, Dec 10, 2025](https://clickhouse.com/blog/introducing-pg_clickhouse); [ClickBench Blog, Feb 18, 2026](https://clickhouse.com/blog/pg_clickhouse-fastest-analytics-for-postgres)):

- **Deep Type & Pushdown Fidelity (`v0.10`, Sep–Nov 2026)**: Supports PostgreSQL `14`–`19` and ClickHouse `v23`–`26.9+`. `IMPORT FOREIGN SCHEMA` preserves nested `Array(Decimal(12,6))` modifiers, `DateTime64`/`Time64` precision (up to 6 digits), `BFloat16` → `real`, `Int128/256` & `UInt64/128/256` → `numeric` (`UInt64` as `numeric(20,0)`), `FixedString(N)` → unconstrained `text` (byte vs. char semantics), `Nested` (`flatten_nested=0`) → `text[][]`, parameterized `JSON` → `jsonb`, and `AggregateFunction`/`SimpleAggregateFunction` columns ([`pg_clickhouse` Releases](https://github.com/ClickHouse/pg_clickhouse/releases)).
- **Expanded Pushdowns**: Pushes down `COUNT`/`SUM`/`AVG`/`COUNT(DISTINCT)`/`MIN`/`MAX`/`GROUP BY`, ordered-set `percentile_cont()` → `quantile()`, `SEMI JOIN`, `sha224/256/384/512` and `pgcrypto` `digest()`, `encode(bytea, 'hex'|'base64'|'base64url')` (PG 19+), multidimensional array indexing (`WHERE foo[1][1] = 'abc'`), and `cardinality` → `arrayFlattenedLength` on ClickHouse `26.9+`.
- **Kubernetes & WAL Ecosystem**: Publishes official **CloudNativePG (`cnpg`)** extension images (`ghcr.io/ClickHouse/cnpg-pg_clickhouse:{pg_major}-{ver}`), and pairs conceptually with ClickHouse's **September 2026 `WalShadow`** announcement (physical PostgreSQL WAL replication directly into ClickHouse-native blocks with `_lsn`, bypassing logical replication slots, Kafka, and JSON) ([Aiven, Nov 29, 2026](https://aiven.io/blog/stop-torturing-postgresql)).

### Limitations & Vendor Claims vs. Verified Facts

- **Vendor-Reported Benchmark Claim**: ClickHouse (Feb 18, 2026) claims `pg_clickhouse` is _"the fastest Postgres extension on ClickBench"_ because ClickHouse executes the scan/aggregation while Postgres only rewrites the query and converts results ([ClickHouse ClickBench Blog](https://clickhouse.com/blog/pg_clickhouse-fastest-analytics-for-postgres)). Because ClickBench is single-table aggregation-heavy, it does **not** test complex multi-table joins across local Postgres heap tables and remote ClickHouse tables.
- **Unpushed Query Shapes**: The upstream roadmap explicitly lists **10 remaining un-pushed-down TPC-H queries**, `UNION` pushdown, and full subquery/CTE pushdown as ongoing work ([`pg_clickhouse` README](https://github.com/clickHouse/pg_clickhouse)). If a query fails to push down, Postgres pulls raw rows across the network and collapses performance.

## Concrete Relevance to `developing-today/code`

1. **`Fleet` & `Talos` (`CloudNativePG`) + Cloudflare R2**:
   - **If you want Postgres-native transactional cold tiering to R2 without running ClickHouse**: **`pg_lake v3.5.3` (Apache-2.0)** with a memory-capped `pgduck_server` sidecar (`--memory_limit`, `--cache_dir`, S3-compatible R2 secret) gives atomic hot-to-Iceberg archival and standard Iceberg files readable by DuckDB/Lakekeeper/Cloudflare R2 Data Catalog.
   - **If you want lightweight, zero-compaction R2 analytics from Rust/Workers/DuckDB**: **`DuckLake 1.1`** (with CNPG Postgres purely as the metadata catalog) avoids both `pg_lake`'s heavy C++/vcpkg extension build and Iceberg snapshot-compaction overhead.
2. **`Atlas` & High-Volume Observability / Analytics**:
   - If `Atlas` or `Fleet` telemetry already runs a ClickHouse cluster, **`pg_clickhouse` (`v0.11.1` via CNPG ImageVolume)** provides zero-rewrite SQL federation from Postgres (`search_path` swap) with Apache-2.0 licensing—provided queries are verified via `EXPLAIN` to push down cleanly rather than pulling raw rows.

## Primary Sources & References

- [GitHub `Snowflake-Labs/pg_lake` (Apache-2.0, `pgduck_server` Architecture)](https://github.com/Snowflake-Labs/pg_lake)
- [`pg_lake` Official Documentation (`USING iceberg`, Transactional Archival)](https://snowflake-labs.github.io/pg_lake/)
- [Snowflake Engineering Blog: Introducing `pg_lake` (Nov 4, 2025)](https://www.snowflake.com/en/blog/engineering/pg-lake-postgres-lakehouse-integration/)
- [`pg_lake` Architecture & Build Notes (`CLAUDE.md` & `building-from-source.md`)](https://github.com/Snowflake-Labs/pg_lake/blob/main/CLAUDE.md)
- [PGEXT `pg_lake v3.5.3` Package Reference](https://ext.pgsty.com/e/pg_lake/)
- [GitHub `ClickHouse/pg_clickhouse` (Apache-2.0, CNPG Extension, Roadmap)](https://github.com/clickHouse/pg_clickhouse)
- [GitHub `ClickHouse/pg_clickhouse` Releases (`v0.10`–`v0.11.1`, through Nov 6, 2026)](https://github.com/ClickHouse/pg_clickhouse/releases)
- [ClickHouse Blog: Introducing `pg_clickhouse` (Dec 10, 2025)](https://clickhouse.com/blog/introducing-pg_clickhouse)
- [ClickHouse Blog: `pg_clickhouse` on ClickBench (Feb 18, 2026)](https://clickhouse.com/blog/pg_clickhouse-fastest-analytics-for-postgres)
- [Aiven Blog: Stop Torturing PostgreSQL (`pg_clickhouse` & Sep 2026 `WalShadow`, Nov 29, 2026)](https://aiven.io/blog/stop-torturing-postgresql)
- [DuckLake FAQ (`1.0` Apr 2026, `1.1` Oct 2026)](https://ducklake.select/faq)
- [MotherDuck Release Notes (Cloudflare R2 Data Catalog Jul 2026, DuckDB 2.0 & DuckLake 1.1 Dec 2026)](https://motherduck.com/docs/about-motherduck/release-notes/)
