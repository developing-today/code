# TimescaleDB 2.22 to 2.32.3 (2025–2026): TigerData Rebrand, Hypercore Columnstore, Adaptive Integer Compressor, Deferred Chunk Append, Background-Worker Hardening, TSL vs. Apache 2.0, and CloudNativePG ImageVolume

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Tracking Issue**: `Refs #20785`
- **Target Projects**: `fleet`, `atlas`, `super`, `launchpad`, Talos / CloudNativePG homelab
- **Last Verified**: 2027-01-02
- **Status**: Active research reference (static audit complete; producer-side)

## Executive Summary

Between late 2025 and December 2026, **TimescaleDB** — developed by **TigerData** (rebranded from Timescale Inc. in June 2025) — advanced from **`2.22`/`2.23`** through **`2.32.3`** (December 10, 2026) into a much faster hybrid rowstore/columnstore extension on **PostgreSQL 16, 17, and 18** (with PostgreSQL 15 dropped in `2.29.0`). Rather than forcing teams to stand up a separate telemetry engine alongside relational metadata, TimescaleDB 2.22–2.32 eliminated several long-standing PostgreSQL hypertable bottlenecks: linear chunk-count planning overhead (`DeferredChunkAppend`), superuser background-worker privilege escalation surfaces (`2.32.0` loader hardening), trigger-heavy continuous aggregate invalidation, and slow `UPDATE`/`DELETE`/point-lookup paths over compressed columnstore chunks.

At the same time, two architectural boundaries remain decisive for `developing-today/code`:
1. **License Split (`Apache 2.0` vs. `TSL`)**: Core hypertables are Apache 2.0, whereas **columnstore compression, continuous aggregates, and most advanced analytical features require the source-available Timescale License (TSL)** — free for internal self-hosting on Talos/homelab, but restricted from offering modified Community Edition as a hosted DBaaS.
2. **Single-Node Postgres Core vs. Dedicated TSDB/OLAP Engines**: For mixed relational + time-series workloads on **CloudNativePG** (now mountable cleanly via Kubernetes 1.35+ `ImageVolume` extension catalogs on PostgreSQL 18), TimescaleDB is the lowest-friction choice; for multi-million-point/sec raw ingest or permissive Apache 2.0 horizontal clustering, [QuestDB](./questdb-90-to-100-2025-2026-zero-gc-java-rust-time-series-qwp-arrow-parquet-bloom-filters-enterprise-tiered-storage-boundary-and-vs-clickhouse-timescaledb-victoriametrics-for-fleet-and-atlas-2026.md), [ClickHouse](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md), [InfluxDB 3](./influxdb-3-core-and-enterprise-39-to-312-2025-2026-rust-fdap-datafusion-52-parquet-object-storage-python-processing-engine-open-core-boundaries-and-vs-questdb-victoriametrics-for-fleet-and-r2-2026.md), or [VictoriaMetrics](./prometheus-30-to-316-native-histograms-utf8-remote-write-20-and-otlp-vs-victoriametrics-v1158-and-mimir-on-talos-2026.md) remain stronger fits.

## Architecture & 2025–2026 Evolution (`2.22` → `2.32.3`)

Release milestones are verified against [TimescaleDB CHANGELOG.md](https://github.com/timescale/timescaledb/blob/main/CHANGELOG.md), [TimescaleDB GitHub Releases](https://github.com/timescale/timescaledb/releases), [Tiger Data Changelog](https://www.tigerdata.com/docs/get-started/news/new), and the [TimescaleDB 2.22 & 2.23 Release Blog](https://www.tigerdata.com/blog/timescaledb-2-22-2-23-90x-faster-distinct-queries-postgres-18-support-configurable-columnstore-indexes-uuidv7).

| Release | Date | Architectural & Operational Milestones |
| :--- | :--- | :--- |
| **2.22 & 2.23** | Nov 2025 | **PostgreSQL 18 support**; zero-config hypertables + automatic 7-day columnstore policy in `CREATE TABLE`; **Direct-to-Columnstore `INSERT`** tech preview (`timescaledb.enable_direct_compress_insert`); **UUIDv7 partitioning** & default UUIDv7 compression (`timescaledb.enable_uuid_compression`); explicit Bloom & Min/Max sparse columnstore indexes; **trigger-free CAgg invalidation** (10–20% DML gain; WAL-based invalidation retired); set-returning functions in CAggs; concurrent chunk merging; unlogged hypertables. |
| **2.29.0 / 2.29.1** | Jul–Aug 2026 | Drops PostgreSQL 15 (supports PG 16/17/18); **DML chunk exclusion** (row-exclusive locks only on modified chunks); vectorized columnar CSE, `first`/`last` via `ColumnarIndexScan` sparse metadata, and row-by-row decompression for `ORDER BY time DESC LIMIT 1`; incremental & concurrent CAgg refresh; security fixes (`#10360`, `#10379`, `#10386`). |
| **2.30.0** | Q3 2026 | **`DeferredChunkAppend`** custom scan (`timescaledb.enable_deferred_chunk_append`) eliminating linear chunk-count planning cost on `ORDER BY ... LIMIT`; **Segmentwise Batch Sorted Merge** (`ts_guc_enable_decompression_sorted_merge`) for overlapping compressed batches (`ORDER BY device, time`); DML support for concurrent compaction (`#10354`); custom toaster for compression (`#10388`); `FOR TABLES IN SCHEMA` logical replication publications include hypertable chunks (`#10128`). |
| **2.31.0** | Oct 20, 2026 | Vectorized key processing for bulk decompression on columnstore `UPDATE`/`DELETE` + parallel single-chunk expression grouping (**vendor claim**: up to 6.5x faster); preview of **Adaptive Integer Compressor (AIC)** (`timescaledb.enable_aic_compression`; **vendor claim**: up to 20% better integer compression, up to 2x faster decompression); `enable_columnarscan_metadata_only` (default on); `move_to_columnstore_tuple_sort_limit`; `cagg_refresh_stats_level`. |
| **2.32.0 – 2.32.3** | Nov 11 – Dec 10, 2026 | Major **proactive security hardening** (`2.32.0` loader changes require PostgreSQL restart): background worker scheduler runs as **database owner instead of superuser** (`#10983`), DB ownership checks before stopping/restarting jobs (`#10966`), DB owners can manage background workers without superuser (`#10953`), telemetry job runs as DB owner (`#10960`), and internal catalog sequence user-switching removed (`#10927`). Patch releases `2.32.1` (Nov 19), `2.32.2` (Dec 1 — `#10487` planner/execution snapshot race, `#11136` no `search_path` for chunk constraint operators), and `2.32.3` (Dec 10 — `#10909` nested uncorrelated subquery fix, `#10944` vectorized filter constant fix). |

## Design Trade-Offs & Failure Modes

### 1. Licensing Boundary: Apache 2.0 vs. Timescale License (TSL)

Per [Tiger Data Editions Documentation](https://www.tigerdata.com/docs/get-started/choose-your-path/timescaledb-editions) and the [GridDB vs. TimescaleDB 2026 comparison](https://www.griddb.net/en/blog/griddb-vs-timescaledb/), operators inspect their active mode with `SHOW timescaledb.license;` (`timescale` = Community Edition/TSL default, `apache` = Apache 2.0 only):

- **Apache 2.0 Edition**: Permissive open source; may be modified and offered as a managed service, but **excludes columnstore compression, continuous aggregates, and most advanced policies**.
- **Community Edition (TSL)**: Source-available; free for self-hosted production and internal services, but prohibits offering modified Community Edition as a hosted DBaaS.
- **Horizontal Scale**: Self-hosted TimescaleDB is primarily single-node PostgreSQL with streaming replication / HA (e.g., Patroni or CloudNativePG); horizontal multi-node scale-out is a commercial/Tiger Cloud boundary.

### 2. Operational Failure Modes & Upgrade Gotchas

- **AIC Downgrade Lock-In**: Chunks compressed with the **Adaptive Integer Compressor (AIC)** (`timescaledb.enable_aic_compression`) block downgrades until explicitly recompressed with the downgrade script ([Tiger Data Changelog](https://www.tigerdata.com/docs/get-started/news/new)).
- **Loader Restart & `psql -X` Discipline**: Security loader changes in `2.32.0` (`#10966`, `#10983`) require a full PostgreSQL restart to take effect, and upgrades should be executed with `psql -X` so `.psqlrc` cannot prematurely load an older shared library ([TimescaleDB Releases](https://github.com/timescale/timescaledb/releases)).
- **GUC Renames & Debug-Only Flags**: `timescaledb.enable_columnarscan` was renamed to `timescaledb.debug_enable_columnarscan`, and direct-compress batch sorting GUCs moved to debug builds only.
- **Unbounded Recompression Memory**: Use `move_to_columnstore_tuple_sort_limit` (introduced in `2.31.0`, default `0` = unlimited) on memory-constrained Kubernetes pods to prevent OOM kills during large chunk compressions.

## Deployment on Kubernetes, CloudNativePG & Cross-Platform Implications

### CloudNativePG + Kubernetes 1.35+ `ImageVolume`

In late 2026, [CloudNativePG 1.29–1.30+](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md) combined with [PostgreSQL 18](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md) `extension_control_path` and Kubernetes 1.35+ `ImageVolume` (containerd 2.1.0+ / CRI-O 1.31+) allows **TimescaleDB** (alongside PostGIS, Apache AGE, and `wal2json`) to be mounted declaratively from OCI extension image catalogs without maintaining custom PostgreSQL container images ([CNPG Recipe 26](https://www.gabrielebartolini.it/articles/2026/08/cnpg-recipe-26-extension-image-catalogs/), [OpenEverest CNPG Extensions Note](https://openeverest.io/new/2026-10-15-cloudnativepg-postgres-extensions/)). Note that `2.32.0` loader updates still require rolling pod restarts in CNPG.

### Cross-Platform, Wasm & Android Implications

TimescaleDB is a native C PostgreSQL server extension (`x86_64`/`arm64` Linux) and does **not** run embedded inside browser Wasm or Android apps. For `id` or `launchpad` edge clients, pair local SQLite/Turso/PGlite sync on Android/Wasm with server-side PostgreSQL + TimescaleDB for time-series rollups, audit logs, and telemetry retention.

## Comparative Fit for `developing-today/code` (`fleet`, `atlas`, `super`)

| System | License (Core / Full) | Strengths | Best Fit in `developing-today/code` |
| :--- | :--- | :--- | :--- |
| **TimescaleDB 2.32.x** | Apache 2.0 / TSL | Full PostgreSQL 18 SQL, joins with relational tables, columnstore (vendor-claimed up to 95% compression), CAggs, CNPG `ImageVolume` | `fleet` / `super` operational telemetry, audit trails, and event tables that must `JOIN` directly with Postgres app state |
| **[QuestDB](./questdb-90-to-100-2025-2026-zero-gc-java-rust-time-series-qwp-arrow-parquet-bloom-filters-enterprise-tiered-storage-boundary-and-vs-clickhouse-timescaledb-victoriametrics-for-fleet-and-atlas-2026.md)** | Apache 2.0 / Commercial | Ultra-high tick/sensor ingest, zero-GC Java/Rust, Arrow/Parquet | High-frequency telemetry or benchmark streams without relational joins |
| **[ClickHouse](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md)** | Apache 2.0 / Commercial | Petabyte-scale OLAP, Iceberg/Vortex, high-cardinality analytics | `atlas` large-scale analytical queries and log/event warehousing |
| **[InfluxDB 3](./influxdb-3-core-and-enterprise-39-to-312-2025-2026-rust-fdap-datafusion-52-parquet-object-storage-python-processing-engine-open-core-boundaries-and-vs-questdb-victoriametrics-for-fleet-and-r2-2026.md)** | MIT or Apache 2.0 / Enterprise | Rust FDAP/DataFusion, Parquet on object storage (R2) | Object-storage-native time-series with minimal local block storage |
| **[VictoriaMetrics](./prometheus-30-to-316-native-histograms-utf8-remote-write-20-and-otlp-vs-victoriametrics-v1158-and-mimir-on-talos-2026.md)** | Apache 2.0 | Prometheus `remote_write` / PromQL efficiency, lightweight clustering | Talos homelab & `fleet` infrastructure metrics scraping |

### Concrete Recommendations

1. **Standardize on TimescaleDB `>=2.32.3` on PostgreSQL 18 via CNPG `ImageVolume`** wherever `fleet` or `super` already runs CloudNativePG and needs time-partitioned event/audit tables (`UUIDv7` keys + automatic columnstore) without introducing a second database engine.
2. **Enforce `move_to_columnstore_tuple_sort_limit` and non-superuser DB owners**: Take advantage of `2.32.0`'s non-superuser background-worker scheduler (`#10983`, `#10953`) so tenant databases on shared CNPG clusters never require superuser privileges for retention or compression jobs.
3. **Gate AIC (`enable_aic_compression`) in staging first**: Validate rollback procedures before enabling AIC on production hypertables because AIC-compressed chunks block in-place downgrades.
4. **Verify TSL acceptability per workload**: Keep internal self-hosted `fleet`/homelab telemetry on TSL Community Edition; if any external DBaaS/hosted multi-tenant offering is planned, verify Apache 2.0-only vs. QuestDB/ClickHouse/VictoriaMetrics boundaries upfront.

## Related Research Catalog Entries

- [CloudNativePG 1.28 to 1.30: Lease Failover, Image Catalog Extensions, DatabaseRole CRD & CVE-2026-44477](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
- [PostgreSQL 18 to 19: Async I/O, REPACK CONCURRENTLY, WAIT FOR LSN & OAuth2](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md)
- [QuestDB 9.0 to 10.0 vs. ClickHouse, TimescaleDB & VictoriaMetrics](./questdb-90-to-100-2025-2026-zero-gc-java-rust-time-series-qwp-arrow-parquet-bloom-filters-enterprise-tiered-storage-boundary-and-vs-clickhouse-timescaledb-victoriametrics-for-fleet-and-atlas-2026.md)
- [InfluxDB 3 Core & Enterprise (3.9–3.12): Rust FDAP, DataFusion & Parquet](./influxdb-3-core-and-enterprise-39-to-312-2025-2026-rust-fdap-datafusion-52-parquet-object-storage-python-processing-engine-open-core-boundaries-and-vs-questdb-victoriametrics-for-fleet-and-r2-2026.md)
- [ClickHouse 25.8 to 26.12: Iceberg, Vortex, QBit Vectors & SharedMergeTree Boundary](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md)
- [Prometheus 3.0 to 3.16 vs. VictoriaMetrics v1.158 & Mimir on Talos](./prometheus-30-to-316-native-histograms-utf8-remote-write-20-and-otlp-vs-victoriametrics-v1158-and-mimir-on-talos-2026.md)

## Sources

- [TimescaleDB CHANGELOG.md (GitHub)](https://github.com/timescale/timescaledb/blob/main/CHANGELOG.md)
- [TimescaleDB Releases (GitHub)](https://github.com/timescale/timescaledb/releases)
- [Tiger Data Docs — Changelog](https://www.tigerdata.com/docs/get-started/news/new)
- [Tiger Data Blog — TimescaleDB 2.22 & 2.23 Release](https://www.tigerdata.com/blog/timescaledb-2-22-2-23-90x-faster-distinct-queries-postgres-18-support-configurable-columnstore-indexes-uuidv7)
- [Tiger Data Docs — Compare TimescaleDB Editions (Apache 2 vs. Community/TSL)](https://www.tigerdata.com/docs/get-started/choose-your-path/timescaledb-editions)
- [Tiger Data — The Best Time-Series Databases Compared (2026)](https://www.tigerdata.com/learn/the-best-time-series-databases-compared)
- [Tiger Cloud Status — TimescaleDB 2.32.2 Release](https://status.tigerdata.com/incidents/c68da12c-09a3-43df-91a5-362e7f7da4a1)
- [GridDB Blog — Comparing GridDB and TimescaleDB (Sept 2026)](https://www.griddb.net/en/blog/griddb-vs-timescaledb/)
- [Gabriele Bartolini — CNPG Recipe 26: Extension Image Catalogs (Aug 2026)](https://www.gabrielebartolini.it/articles/2026/08/cnpg-recipe-26-extension-image-catalogs/)
- [OpenEverest — CloudNativePG First-Class PostgreSQL Extensions (Oct 2026)](https://openeverest.io/new/2026-10-15-cloudnativepg-postgres-extensions/)
