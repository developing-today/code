# Apache Paimon 1.0 (LSM Streaming Lakehouse) vs. Apache Iceberg v3/v4, Hudi 1.0 & DuckLake (2026)

- **Slug**: `apache-paimon-10-lsm-streaming-lakehouse-vs-iceberg-v3-hudi-10-and-ducklake-2026`
- **Category**: Analytical Storage, Lakehouse Table Formats & Streaming Ingestion
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Paimon 1.0 vs. Iceberg v3 & DuckLake Selection Guide for Launchpad Starter](./paimon-10-vs-iceberg-v3-and-ducklake-selection-guide-for-launchpad-starter.md)
  - [DuckLake 1.0 SQL Catalog vs. Apache Iceberg v3 (2026)](./ducklake-10-sql-catalog-vs-apache-iceberg-v3-2026.md)
  - [Cloudflare Durable Objects SQLite & R2 Iceberg (2026)](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

By mid-to-late **2026**, open lakehouse table formats settled into four distinct architectural niches rather than collapsing into a single format ([Lakehouse Table Formats in 2026](https://dev.to/alexmercedcoder/lakehouse-table-formats-in-2026-iceberg-delta-lake-hudi-paimon-and-ducklake-how-they-work-p1k), [Atlan: Apache Paimon vs. Iceberg](https://atlan.com/know/iceberg/apache-paimon-vs-iceberg/)). **Apache Paimon `1.0`** claimed the **streaming-native** niche using **LSM trees on primary-key tables** for high-frequency CDC upserts, while **Apache Iceberg** remained the broadest multi-engine analytical standard (with Iceberg v4 discussions absorbing Paimon's streaming commit economics and **DuckLake**'s SQL-database metadata model), **Apache Hudi `1.0`** doubled down on database-grade indexing, and **Delta Lake** anchored the largest single-vendor ecosystem.

## 2. Architectural Comparison (2026)

| Dimension                | Apache Paimon `1.0`                                                                                                                                                     | Apache Iceberg (v2/v3 → v4)                                                                | Apache Hudi `1.0`                                                                                                                                                                                               | DuckLake                                                                   |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| **Core Storage Layout**  | **LSM trees** on primary-key tables (streaming compaction) ([Atlan](https://atlan.com/know/iceberg/apache-paimon-vs-iceberg/))                                          | Immutable Parquet/ORC data files + atomic snapshots & manifest trees                       | Copy-on-Write / Merge-on-Read with database-grade indexing ([2026 Format Survey](https://dev.to/alexmercedcoder/lakehouse-table-formats-in-2026-iceberg-delta-lake-hudi-paimon-and-ducklake-how-they-work-p1k)) | Parquet data files + **SQL database** for all table metadata               |
| **Sweet Spot**           | High-throughput CDC & streaming-first upserts (Flink-centric)                                                                                                           | Multi-engine batch/analytical lakehouses (Spark, Trino, Flink, DuckDB, Cloudflare R2)      | Streaming ETL with heavy record-level indexing                                                                                                                                                                  | Lightweight single-node/small-cluster analytics without catalog JSON churn |
| **Cross-Engine Interop** | Can publish Iceberg-compatible metadata, but **Paimon deletion vectors require Iceberg v3 readers** ([Atlan](https://atlan.com/know/iceberg/apache-paimon-vs-iceberg/)) | Widest native reader/writer ecosystem across cloud & OSS engines                           | Broad on paper, shallower mindshare than Iceberg                                                                                                                                                                | DuckDB-first with emerging SQL-catalog adapters                            |
| **Key Trade-Off**        | Shallower native multi-engine read support outside Flink/StarRocks; relies on translation layers                                                                        | Classic manifest/JSON commit overhead on tiny frequent streaming commits (driving v4 work) | Higher operational/compaction tuning complexity                                                                                                                                                                 | Requires an external transactional SQL DB for metadata                     |

## 3. Interoperability & Failure Modes

- **Iceberg v3 Reader Gate for Paimon Interop**: Teams attempting to write with Paimon `1.0` (for fast LSM upserts) and read via Iceberg-compatible metadata must verify that every downstream analytical engine supports **Iceberg format v3**—otherwise Paimon's deletion vectors will fail or require expensive eager compaction ([Atlan](https://atlan.com/know/iceberg/apache-paimon-vs-iceberg/)).
- **Spec Cross-Pollination**: Rather than betting on a niche engine-specific format for small teams, watch how Iceberg v4 absorbs both Paimon's low-latency streaming commit patterns and DuckLake's database-backed metadata argument ([Lakehouse Table Formats in 2026](https://dev.to/alexmercedcoder/lakehouse-table-formats-in-2026-iceberg-delta-lake-hudi-paimon-and-ducklake-how-they-work-p1k)).

## 4. Concrete Relevance to `developing-today/code` (`launchpad`, `fleet` & Cloudflare R2)

- **Stick to Iceberg (R2 Data Catalog) or DuckLake Over Paimon**: Because `developing-today/code` does not operate an Apache Flink cluster and leans heavily on **Cloudflare R2** and **DuckDB/SQLite**, **Apache Iceberg** (for multi-engine R2 catalog interop) and **DuckLake** (for ultra-simple Postgres/SQLite-backed metadata on homelab/edge) beat Paimon `1.0` on operational simplicity.
- **When Paimon Would Flip the Decision**: Revisit Paimon `1.0` only if `fleet` or `launchpad` introduces a Flink-backed high-rate primary-key CDC pipeline where Iceberg's small-file commit overhead becomes a bottleneck.

## 5. Verification & Epistemic Notes

- **Verified Facts**: Apache Paimon `1.0` LSM-tree primary-key architecture, Iceberg-compatible metadata publishing with Iceberg format v3 requirement for Paimon deletion vectors, Apache Hudi `1.0` database-grade indexing focus, DuckLake's SQL-database metadata approach, and Iceberg v4's absorption of streaming commit economics and metadata-DB debates are verified from published 2025–2026 lakehouse engineering comparisons (`atlan.com` and `dev.to`).
