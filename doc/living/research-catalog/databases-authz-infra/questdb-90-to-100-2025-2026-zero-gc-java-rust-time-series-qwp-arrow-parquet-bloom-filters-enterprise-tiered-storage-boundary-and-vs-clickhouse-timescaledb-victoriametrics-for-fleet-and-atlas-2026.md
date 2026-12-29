# `QuestDB` `9.0`–`10.0` (`2025`–`2026`): Zero-GC Java/C++/Rust Time-Series Engine, `QWP` Arrow Wire Protocol, Parquet Bloom Filters, Enterprise Cold-Tiering Boundary & vs. ClickHouse, TimescaleDB & VictoriaMetrics for `fleet` and `atlas`

- **Category**: `databases-authz-infra`
- **Lane**: `research-library-lane4` (`lane4-b174`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-29`
- **Next Refresh**: `2027-06-29`
- **Tracking**: `Refs #20785`
- **Related**:
  - [ClickHouse `25.8`–`26.12` (Iceberg, Vortex, QBit & SharedMergeTree FOSS Boundary)](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md)
  - [DuckDB `2.0` LTS & DuckLake `1.1` SQL Lakehouse on Cloudflare R2](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md)
  - [Prometheus `3.0`–`3.16` vs. VictoriaMetrics `v1.158` & Mimir on Talos](./prometheus-30-to-316-native-histograms-utf8-remote-write-20-and-otlp-vs-victoriametrics-v1158-and-mimir-on-talos-2026.md)
  - [Cloudflare R2 `2025`–`2027` Pricing Shift & Nix Cache Economics](./cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md)
  - [RisingWave `v2.8`–`v3.2-rc1` Rust Streaming SQL & Iceberg v3 Open-Core Boundary](./risingwave-v28-to-v32-rc1-2025-2026-rust-streaming-sql-hummock-object-store-lsm-datafusion-iceberg-v3-open-core-boundary-and-vs-materialize-feldera-for-fleet-atlas-and-launchpad-2026.md)
  - [Quickwit `0.9.0`–`0.9.1` & Tantivy Object-Storage Splits vs. ClickHouse](./quickwit-090-091-and-tantivy-024-to-026-2025-2026-datadog-acquisition-apache2-relicense-object-storage-splits-r2-otel-and-vs-clickhouse-for-fleet-and-id-2026.md)

## 1. Executive Summary

Between July 2025 and September 2026, **QuestDB** evolved from a fast single-node time-series engine (`8.x`) into a multi-tiered, Parquet-native streaming analytical engine across **`9.0`**, **`9.3.x`**, and **`10.0`** ([QuestDB 9.0.0 Release](https://community.questdb.com/t/questdb-9-0-0-release/886), [QuestDB 2025 Year in Review](https://questdb.com/blog/questdb-2025-year-in-review/), [QuestDB Community Announcements](https://community.questdb.com/tag/announcement/9)):

- **Core Architecture**: Written in **zero-GC Java + C++** (Apache 2.0 OSS), with a **Rust layer added in QuestDB Enterprise** for high availability and replication ([QuestDB vs. ClickHouse, Mar/Aug 2026](https://questdb.com/blog/clickhouse-vs-questdb-comparison/)). Uses a three-tier design: durable Write-Ahead Log (WAL) for out-of-order ingestion → native time-partitioned columnar files with SIMD/JIT-compiled filters → Apache Parquet partitions for warm/cold storage.
- **2025–2026 Feature Leap**: Shipped N-dimensional `DOUBLE[]` arrays, Binary ILP v2, Materialized Views 2.0 (`MANUAL`/`TIMER`/`PERIOD`), `3.3x` faster `DEDUP` (`~1.7M rows/s`), `ASOF JOIN ... TOLERANCE`, dynamic `WINDOW JOIN`, Parquet Bloom filters (`9.3.4`), and **`QWP` (QuestDB Wire Protocol) in `10.0` (Aug 2026)**—sending binary columns up to `3.6x` faster than text ILP and streaming reads back as **Apache Arrow**.
- **Open-Core Boundary & Adoption Threshold for `fleet` / `atlas`**: OSS Apache 2.0 supports manual in-place `ALTER TABLE ... CONVERT PARTITION TO PARQUET` and `COPY TO` Parquet exports, **but automated object-storage cold tiering (S3/Azure/GCS), WAL replication/HA, OAuth2/OIDC, and audit logging are QuestDB Enterprise features** ([QuestDB vs. TimescaleDB](https://questdb.com/blog/timescaledb-vs-questdb-comparison/)). For `fleet` observability metrics, stick with **VictoriaMetrics/Prometheus**; for general OLAP/logs, stick with **ClickHouse/DuckDB/DuckLake on R2**. Adopt QuestDB OSS specifically when a `fleet` or `atlas` workload needs **high-frequency single-row-to-millions event streaming, sub-2 ms `LATEST ON` / `ASOF JOIN` queries, and open Parquet handoff to DuckDB/R2**.

## 2. Architecture & Storage Engine (`9.0`–`10.0`)

Verified from [QuestDB Parquet Docs](https://questdb.com/docs/concepts/parquet/), [QuestDB vs. TimescaleDB](https://questdb.com/blog/timescaledb-vs-questdb-comparison/), and [QuestDB vs. ClickHouse](https://questdb.com/blog/clickhouse-vs-questdb-comparison/):

- **Three-Tier Storage Pipeline**:
  1. **Tier 1 — Hot Ingest (WAL)**: Incoming rows append to a durable Write-Ahead Log (`WAL`) before processing, buffering and sorting out-of-order arrivals without stalling writers. In Enterprise, WAL segments ship asynchronously to object storage/NFS so replicas bootstrap cleanly.
  2. **Tier 2 — Native Time-Partitioned Columnar Files**: Data commits into per-column files partitioned by time (`PARTITION BY DAY`, etc.). Queries read only referenced columns using SIMD vectorization and JIT-compiled filter expressions across all cores.
  3. **Tier 3 — Parquet Partitions (Warm Local / Cold Object Storage)**: Historical partitions convert in place to Apache Parquet (`ALTER TABLE ... CONVERT PARTITION TO PARQUET`), remaining directly queryable via QuestDB SQL (`SHOW PARTITIONS` exposes `isParquet` and `parquetFileSize`) or readable externally by DuckDB/Arrow/Python with zero duplication.
- **Ingestion & Query Wire Protocols**:
  - **ILP/HTTP & Binary ILP v2 (`9.0`)**: Text InfluxDB Line Protocol extended with binary `DOUBLE` and `DOUBLE[]` encoding plus gzip HTTP compression (`9.1.0+`; [QuestDB Changelog](https://questdb.com/docs/changelog/)).
  - **QWP (`10.0`, Aug 2026)**: Binary columnar ingestion protocol (`up to 3.6x faster` over the network than text ILP per vendor notes) that streams query reads back as **Apache Arrow**.
  - **PGWire**: PostgreSQL wire protocol compatibility for standard SQL clients, Grafana, and dbt (with forward-only cursor caveats).
- **Time-Series SQL Extensions**:
  - `LATEST ON timestamp PARTITION BY symbol` (purpose-built lastpoint retrieval), `SAMPLE BY` (time-bucket downsampling), `ASOF JOIN ... TOLERANCE` (binary-search sparse time alignment, `9.0`), `WINDOW JOIN` (`9.3.4`), and `Materialized Views 2.0` (`MANUAL`, `TIMER`, `PERIOD` calendar-aligned refresh modes).

## 3. Release Timeline & Evolution (`2025`–`2026`)

| Release                   | Date                | Key Capabilities                                                                                                                                                                  | Source                                                                                                                                                           |
| :------------------------ | :------------------ | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`9.0.0`**               | Jul 15, 2025        | N-dimensional `DOUBLE[]` arrays, Binary ILP v2, Materialized Views 2.0 (`MANUAL`/`TIMER`/`PERIOD`), `3.3x` faster `DEDUP` (`~1.7M` vs. `~520k rows/s`), `ASOF JOIN ... TOLERANCE` | [QuestDB 9.0.0](https://community.questdb.com/t/questdb-9-0-0-release/886), [2025 Review](https://questdb.com/blog/questdb-2025-year-in-review/)                 |
| **`9.1.x`–`9.2.x`**       | Oct–Dec 2025        | `COPY (...) TO '...parquet'` query-level Parquet export (`9.1.1`), gzip ILP/HTTP compression, reduced resource cost on high-frequency updates (`9.2.3`)                           | [2025 Review](https://questdb.com/blog/questdb-2025-year-in-review/), [Changelog](https://questdb.com/docs/changelog/)                                           |
| **`9.3.4` / Ent `3.2.4`** | Dec 2025 – Mar 2026 | Dynamic `WINDOW JOIN`, per-column & explicit **Parquet Bloom filters** (`BLOOM_FILTER` + configurable FPP), array analytics                                                       | [QuestDB Community](https://community.questdb.com/t/questdb-9-0-0-release/886), [Parquet Docs](https://questdb.com/docs/concepts/parquet/)                       |
| **`10.0`**                | Aug–Sep 2026        | **QWP** binary columnar wire protocol (up to `3.6x` faster network ingest vs. text ILP, Apache Arrow streaming reads)                                                             | [Community Announcements](https://community.questdb.com/tag/announcement/9), [ClickHouse Comparison](https://questdb.com/blog/clickhouse-vs-questdb-comparison/) |

## 4. Benchmarks & Comparative Evaluation (`2025`–`2026`)

_Provenance note_: The TSBS throughput and query numbers below are **vendor-published by QuestDB** (Aug 2026 on AWS EC2 `r8a.8xlarge`: 32 vCPU AMD EPYC, 256 GB RAM, GP3 EBS at 20,000 IOPS / 1 GB/s, warm query cache, default configs, TSBS client co-located on host; predating `10.0` QWP; [QuestDB vs. ClickHouse](https://questdb.com/blog/clickhouse-vs-questdb-comparison/), [QuestDB vs. InfluxDB](https://questdb.com/blog/influxdb-vs-questdb-comparison/)). Independent third-party verification is noted separately.

| Engine                     | License / Core Lang                                  | TSBS Ingest (1k → 1M Hosts, Vendor)                                   | Query Sweet Spot                                                                                                                | Primary Limitation vs. QuestDB                                                                                                                                                   |
| :------------------------- | :--------------------------------------------------- | :-------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **QuestDB `9.3.3`–`10.0`** | Apache 2.0 (Java/C++) + Enterprise (Rust HA/tiering) | **`7.14M–8.59M rows/s`** (flat across cardinality)                    | `LATEST ON` (`1.70 ms` vs. ClickHouse `25.60 ms`), short single-host groupby (`2.3–4.1x` faster than ClickHouse), `ASOF JOIN`   | Automated object-store cold tiering & HA are Enterprise-only; no `UPDATE` on Parquet tables; forward-only PGWire cursors                                                         |
| **ClickHouse `26.7.5.10`** | Apache 2.0 (C++)                                     | `~1.67M rows/s` (flat)                                                | Full-table scans (`1.1x`), double-groupby, top-N (`1.4x`), general OLAP & logs                                                  | Batch-oriented: independent [Selfhost.dev (Jul 2026)](https://selfhost.dev/blog/best-time-series-database/) test measured `80 ms` per single-row `INSERT` vs. `2 ms` in Postgres |
| **TimescaleDB**            | Apache 2.0 / TSL (C, Postgres ext.)                  | Lower than QuestDB columnar WAL                                       | Full Postgres OLTP/SQL/JOIN ecosystem; edged QuestDB `1.1x` on shortest 1-host groupby                                          | Row-by-row Postgres executor trails QuestDB `2.2–2.6x` on multi-host columnar scans ([QuestDB vs. TimescaleDB](https://questdb.com/blog/timescaledb-vs-questdb-comparison/))     |
| **InfluxDB v1 / v2**       | MIT (Go)                                             | Collapses under high cardinality (`1.1M → 237K` v1; `618K → 210K` v2) | Legacy Telegraf/Flux ecosystems                                                                                                 | Severe cardinality cliff compared to QuestDB's single columnar table                                                                                                             |
| **VictoriaMetrics**        | Apache 2.0 (Go)                                      | High PromQL/OTLP metrics ingest                                       | Kubernetes/Talos observability & Prometheus remote-write ([Selfhost.dev](https://selfhost.dev/blog/best-time-series-database/)) | Not a general SQL / `ASOF JOIN` / Parquet-export relational time-series engine                                                                                                   |

## 5. Failure Modes, Operational Traps & Enterprise Boundaries

1. **Parquet `UPDATE` Lockout**: `UPDATE` statements are **unsupported on Parquet partitions**, and a WAL table refuses `UPDATE` entirely while _any_ partition is in Parquet format—mutating historical rows requires `DEDUP` upsert inserts instead ([QuestDB Parquet Docs](https://questdb.com/docs/concepts/parquet/)).
2. **Parquet Raw Array Interoperability Trap**: Enabling `cairo.partition.encoder.parquet.raw.array.encoding.enabled` speeds up QuestDB scans and preserves trailing zero-dimensions in multi-dimensional arrays, **but writes QuestDB-private binary bytes** unreadable as standard Parquet `LIST` by DuckDB/Arrow. Keep `RAW_ARRAY_ENCODING = false` (default on `COPY TO` and REST `/exp`) whenever exporting Parquet to external lakehouse readers.
3. **PGWire Forward-Only Cursor Breakage**: QuestDB's PostgreSQL wire protocol does **not** implement scrollable cursors (`DECLARE CURSOR` / `FETCH`), breaking drivers or ORMs that assume full PostgreSQL cursor semantics (e.g., some `psycopg2` patterns; [QuestDB vs. TimescaleDB](https://questdb.com/blog/timescaledb-vs-questdb-comparison/)).
4. **Conversion Write Stalls & Active Partition Rule**: The active (most recent) partition can never be converted to Parquet; converting older partitions briefly blocks writes to the target partition, and late/out-of-order inserts hitting a Parquet partition trigger a full partition rewrite.
5. **OSS vs. Enterprise Split**: Automated Hot→Warm→Cold S3/GCS tiering (which QuestDB claims reduces archival storage cost by 90%+), multi-region WAL replication, OAuth2/OIDC, RBAC, and audit logging require **QuestDB Enterprise**, not Apache 2.0 OSS.

## 6. Cross-Platform, Kubernetes/Talos & Client Implications

- **Talos Linux / Kubernetes (`fleet`)**: QuestDB OSS deploys cleanly as a single-binary / JVM container (`StatefulSet` on local NVMe/TopoLVM or LINSTOR) with predictable off-heap memory (zero-GC design reduces JVM GC pause spikes on `fleet` nodes). Because OSS lacks built-in multi-node HA replication, single-node OSS on Talos should pair with scheduled `ALTER TABLE ... CONVERT PARTITION TO PARQUET` + `rclone`/cron sync to Cloudflare R2 (or LINSTOR/DRBD block replication) rather than assuming clustered failover.
- **Rust / Wasm / Android Clients**: QuestDB's HTTP ILP, QWP binary protocol, and Apache Arrow read streaming integrate cleanly with Rust services (`fleet`, `atlas`) without JNI or heavy PostgreSQL driver quirks; browser/Wasm dashboards query QuestDB via REST (`/exec`, `/exp`) or read exported Parquet files directly via DuckDB-Wasm from R2.

## 7. Concrete Relevance & Actionable Thresholds for `developing-today/code`

1. **`fleet` Observability vs. High-Frequency Event Telemetry**:
   - **Keep VictoriaMetrics + Prometheus** for standard Talos/Kubernetes infrastructure metrics and alerting.
   - **Keep DuckDB / DuckLake / ClickHouse** for broad OLAP analytics and log/trace lakehouses on Cloudflare R2.
   - **Adopt QuestDB OSS (`10.0+`)** only for dedicated high-frequency time-series workloads (e.g., `atlas` sensor/benchmark telemetry, `id` network probe ticks, or `roc-arcade` frame-pacing/latency streams) where **streaming single-row-to-millions ingestion + `<2 ms` `LATEST ON` / `ASOF JOIN` + zero-copy Parquet handoff to DuckDB on R2** beat ClickHouse's batch-insert latency (`80 ms` single-row) and VictoriaMetrics' PromQL-only query model.
2. **OSS Parquet-to-R2 Pattern (Zero Enterprise Lock-In)**:
   - Run a lightweight cron/Kubernetes `CronJob` executing `ALTER TABLE ... CONVERT PARTITION TO PARQUET WHERE timestamp < ...` with `BLOOM_FILTER` on high-cardinality IDs and `RAW_ARRAY_ENCODING = false`, then mirror immutable closed Parquet partitions to Cloudflare R2 for DuckDB/DuckLake archival queries.

## 8. Newly Discovered Related Items & Research Queue

- **`CrowdSec` (`v1.6`–`v1.7`, `2025`–`2026`)**: Collaborative open-source IPS, AppSec WAF rules, and bouncers for Envoy/Cloudflare Workers/Talos edge nodes (carried forward from Lane 4 queue).
- **`Open Cluster Management (OCM)` & `Submariner` (`2025`–`2026`)**: Governance-first multi-cluster policy lifecycle and L3 IPsec/WireGuard cross-cluster networking vs. Karmada and Cilium Cluster Mesh.
- **`GreptimeDB` (`v0.15`–`v1.0`, `2025`–`2026`)**: Pure-Rust Apache 2.0 distributed time-series + observability engine built on Apache DataFusion + Arrow + object storage (direct OSS Rust alternative to QuestDB Enterprise's closed HA/object-tiering layer).

## 9. Primary References

- [QuestDB Community — `QuestDB 9.0.0` Release Notes (Jul 15, 2025)](https://community.questdb.com/t/questdb-9-0-0-release/886)
- [QuestDB Community — Announcements (`QuestDB 10.0` Sep 2026, `9.3.x`)](https://community.questdb.com/tag/announcement/9)
- [QuestDB Blog — QuestDB 2025: Year in Review (Dec 30, 2025)](https://questdb.com/blog/questdb-2025-year-in-review/)
- [QuestDB Docs — Parquet Partitions, Bloom Filters, Array Encoding & Limitations](https://questdb.com/docs/concepts/parquet/)
- [QuestDB Docs — Documentation Changelog (ILP/HTTP Gzip, WAL Cleaner)](https://questdb.com/docs/changelog/)
- [QuestDB Blog — Benchmark & Comparison: QuestDB `9.3.3` vs. ClickHouse `26.7.5.10` & `10.0` QWP (Mar/Aug 2026)](https://questdb.com/blog/clickhouse-vs-questdb-comparison/)
- [QuestDB Blog — TimescaleDB vs. QuestDB: 2026 Benchmark Results & PGWire Limits (Dec 2025 / Aug 2026)](https://questdb.com/blog/timescaledb-vs-questdb-comparison/)
- [QuestDB Blog — Benchmark & Comparison: QuestDB vs. InfluxDB v1/v2 (Dec 2025)](https://questdb.com/blog/influxdb-vs-questdb-comparison/)
- [Selfhost.dev — Best Time-Series Database in 2026: 9 Engines Ranked (Jul 27, 2026)](https://selfhost.dev/blog/best-time-series-database/)
