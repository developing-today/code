# DuckLake `1.0`–`1.1` (SQL-Catalog Lakehouse) vs. Apache Iceberg v3 (2026)

- **Slug**: `ducklake-10-sql-catalog-vs-apache-iceberg-v3-2026`
- **Category**: Open Table Formats & Analytical Storage
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [DuckLake `1.1` vs. R2 Data Catalog Iceberg Decision Starter](./ducklake-vs-r2-iceberg-for-launchpad-and-fleet-starter.md)
  - [Cloudflare Durable Objects SQLite & R2 Data Catalog Iceberg (2026)](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
  - [Turso Rust SQLite & Cloudflare D1 Read Replication (2026)](./turso-limbo-rust-sqlite-and-cloudflare-d1-read-replication-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

On **April 13, 2026**, the DuckDB team released **DuckLake 1.0** alongside DuckDB `1.5.2` (followed by **DuckLake 1.1** later in 2026), delivering a production-ready, backward-compatible lakehouse format that replaces object-storage JSON/Avro metadata trees with **ACID rows in any standard SQL database** (PostgreSQL, MySQL, SQLite, in-process DuckDB, or networked DuckDB via Quack) while keeping open, Iceberg-compatible **Parquet** data files ([DuckLake 1.0 Announcement](https://ducklake.select/2026/04/13/ducklake-10/), [ducklake.select](https://ducklake.select/)). For small-to-midsize teams, DuckLake eliminates Iceberg's metadata-file proliferation and unlocks atomic **multi-table ACID transactions** and **data inlining** (small writes stored directly in the SQL catalog until `CHECKPOINT`), whereas **Apache Iceberg v3** (with deletion vectors and the REST Catalog API) remains the universal multi-engine lingua franca across Spark, Trino, Snowflake, and Cloudflare R2 Data Catalog ([DataLakehouseHub Comparison](https://datalakehousehub.com/blog/2025-09-ultimate-guide-to-open-table-formats/), [Lakehouse Formats 2026](https://dev.to/alexmercedcoder/lakehouse-table-formats-in-2026-iceberg-delta-lake-hudi-paimon-and-ducklake-how-they-work-p1k)).

## 2. Architecture & Design Comparison

| Dimension                | DuckLake (`1.0`–`1.1`)                                                                                           | Apache Iceberg (`v2` / `v3`)                                                                         |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| **Metadata Store**       | ACID SQL database (PostgreSQL, MySQL, SQLite, DuckDB/Quack); zero metadata files on object storage               | Immutable `metadata.json` + Avro manifest lists & manifests on object storage + catalog pointer      |
| **Data Files**           | Open Parquet files (Iceberg-compatible) on local disk or S3/R2                                                   | Open Parquet/ORC/Avro files on object storage                                                        |
| **Small-Write Handling** | **Data Inlining** (default ON, 10-row threshold): inserts/updates/deletes live in SQL catalog until `CHECKPOINT` | Writes new data + delete files (`v2`) or **deletion vectors** (`v3`) per commit; requires compaction |
| **Multi-Table ACID**     | Native (single SQL catalog transaction)                                                                          | Not native across independent tables without catalog-level extensions                                |
| **Ecosystem Breadth**    | DuckDB-first (`ducklake` core extension, autoloaded on `ATTACH`)                                                 | Universal (Spark, Flink, Trino, Snowflake, BigQuery, DuckDB, Cloudflare R2 Data Catalog)             |

### Key DuckLake `1.0`–`1.1` Features

- **Data Inlining**: Small `INSERT`/`UPDATE`/`DELETE` operations (default threshold: 10 rows) never create tiny Parquet files on object storage until `CHECKPOINT` flushes them ([DuckLake 1.0](https://ducklake.select/2026/04/13/ducklake-10/)).
- **Sorted Tables & Spatial Pushdown**: `ALTER TABLE ... SET SORTED BY` improves row-group/file pruning on high-cardinality keys (`id`, timestamps); nested `GEOMETRY` types support `&&` bounding-box filter pushdown.
- **CDC & Compaction Primitives**: Built-in table functions `ducklake_table_insertions`, `ducklake_table_deletions`, `ducklake_table_changes`, `ducklake_snapshots`, and `ducklake_merge_adjacent_files` ([DuckDB 1.5 DuckLake Docs](https://duckdb.org/docs/1.5/core_extensions/ducklake)).

## 3. Trade-Offs, Failure Modes & Limitations

- **Catalog Availability Dependency**: Unlike Iceberg where readers can inspect static object-storage metadata snapshots directly, DuckLake requires live access to the SQL catalog database (though SQLite/PostgreSQL HA or Quack are operationally familiar).
- **Engine Lock-In vs. Interop**: Teams sharing tables across Snowflake, Trino, Spark, and Cloudflare R2 SQL still need **Apache Iceberg** (REST Catalog), whereas DuckDB-centric analytical apps and small-team pipelines get dramatically lower commit/planning overhead from DuckLake ([DuckLake vs. Iceberg Small-Team Benchmark, Nov 2026](https://medium.com/@hikmahtech/ducklake-vs-iceberg-which-table-format-for-a-small-team-72619dc2ae4f)).

## 4. Concrete Relevance to `developing-today/code`

- **`launchpad` & `fleet` Telemetry / Analytics**: Pair **DuckLake `1.1`** (PostgreSQL/SQLite catalog + Cloudflare R2 Parquet storage) for DuckDB-native internal telemetry and frequent small writes (avoiding R2 Data Catalog's \$9/M ops + compaction fees on tiny commits), while using **R2 Data Catalog (Iceberg)** when external multi-engine or R2 SQL (`$2.50/TB`) queries are required.

## 5. Verification & Epistemic Notes

- **Verified Facts**: DuckLake `1.0` April 13, 2026 release with DuckDB `1.5.2`, DuckLake `1.1` availability, default 10-row Data Inlining, Sorted Tables, nested `GEOMETRY` pushdown, CDC functions, and Iceberg v3 deletion vectors are verified from `ducklake.select`, `duckdb.org`, and late-2026 comparative reviews.
