# InfluxDB 3 Core & Enterprise (3.9–3.12, 2025–2026): Rust FDAP Stack, Object-Storage Parquet, Python Processing Engine & Open-Core Boundaries

- **Lane:** Research Library Lane 4 — Databases, AuthZ & Infra (`Refs #20785`)
- **Last Researched:** 2027-01-02 (`BASE_SHA`: `9d7a80ca5f0e7a5e30979a03ab1d30f947dff1a7`)
- **Next Refresh:** 2027-04-02
- **Primary Targets:** `fleet` (observability & telemetry), `atlas`, `launchpad`, Talos Linux + Cloudflare R2 / GCS storage architecture

## 1. Architecture & Evolution (2025–2026)

InfluxDB 3 (Core & Enterprise GA Apr 16, 2025; `v3.9`–`v3.10` Jul 2026; `v3.11`–`v3.12` Oct–Dec 2026) is a ground-up Rust rewrite replacing InfluxDB 1.x/2.x's TSM/TSI storage engine with the **FDAP** stack (**Apache Arrow Flight**, **Apache DataFusion**, **Apache Arrow**, and **Apache Parquet**):

- **Unlimited Tag Cardinality:** Tags are stored as columnar fields rather than in an inverted series index, eliminating the classic TSI high-cardinality OOM cliff.
- **Query Languages (No Flux):** Supports **SQL** and **InfluxQL** via DataFusion (`DataFusion 52.5` in `v3.12`). **Flux is dropped** in v3 (InfluxDB 2 OSS remains supported for Flux workloads; InfluxDB 3 Explorer `1.9` adds a beta Flux-to-SQL converter and first-class InfluxQL).
- **Diskless Object-Storage Write & Query Path:** Incoming line protocol is validated into an in-memory write buffer, flushed to an object-storage WAL once per second (optional `no_sync=true` for lower latency), and kept in a queryable buffer of up to 900 WAL files (~15 minutes). **Core** persists 10-minute immutable **Apache Parquet** files directly to object storage (S3, GCS, Azure Blob, MinIO/S3-compatible stores such as Cloudflare R2, or local filesystem); **Enterprise** and **InfluxDB 3 Cloud** flush recent writes to a time-series-optimized columnar format every 10 seconds with background compaction (`Gen0`/`Gen1`/`L1`/`L2`) and Parquet export for direct DuckDB/Spark/pandas reads without ETL.
- **Caches & Vendor-Claimed Performance:** Built-in **Last Value** and **Distinct Value** caches target sub-10ms last-value queries and sub-30ms distinct metadata queries, returning Arrow batches directly over Arrow Flight without row-serialization overhead _(vendor-reported targets)_.
- **Embedded Python Processing Engine:** Runs an embedded Python VM in-process inside `influxdb3` (requiring the adjacent `python/` directory) with WAL-flush write triggers, cron/scheduled triggers, HTTP endpoint triggers, zero-copy access to Last/Distinct caches, and remote plugin repositories (`gh:` prefix). Replaces legacy Continuous Queries, Tasks, and Kapacitor; in Enterprise clusters it can run on isolated standalone `process` nodes.

## 2. Release Progression (`3.9`–`3.12`, Mid–Late 2026)

- **`3.9`–`3.10` (Q2 2026):** Headless CLI automation, trigger cleanup on database deletion, end-to-end backup/restore, row-level deletes by time range or tag predicate, bulk Parquet directory import, and preview multi-user OAuth/OIDC RBAC (Admin, Auditor, Member).
- **`3.11`–`3.12` (Q3–Q4 2026):** Upgraded to **Apache DataFusion 52.5**, added `influxdb3 update table` column additions, finite `--max-concurrent-queries` and enforced WAL buffer defaults, 3x faster bulk import from object storage, **distributed compaction (beta)**, per-database schema enforcement, and **GA user authentication & RBAC** (Enterprise).

## 3. Open-Core Boundary: Core vs. Enterprise vs. Home Tier

| Dimension                           | InfluxDB 3 Core (`MIT` / `Apache-2.0`)                                                                                                 | InfluxDB 3 Enterprise (Commercial)                                                     | Enterprise Home Tier (Free Non-Commercial)                             |
| ----------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| **Deployment Topology**             | Single-node only                                                                                                                       | Multi-node HA, read replicas, isolated ingest/query/process/compactor nodes            | Single-node, capped at **2 cores** (non-commercial hobby/homelab only) |
| **Compaction & Historical Queries** | **No compactor**; optimized for recent/real-time windows (historically constrained by uncompacted file counts / 72-hour query ceiling) | Multi-generation + distributed compaction (beta in `3.12`) for months/years of history | Full Enterprise compactor & historical queries within 2-core ceiling   |
| **Auth & Security**                 | Operator/token access                                                                                                                  | GA multi-user RBAC (OAuth/OIDC), scoped resource tokens                                | Same Enterprise features, subject to license verification              |
| **Default Schema Limits**           | 5 databases / 2,000 tables (configurable)                                                                                              | 100 databases / 10,000 tables (configurable)                                           | Enterprise defaults                                                    |

## 4. Verified Failure Modes & Operational Gotchas (2026)

- **One-Way `3.12` Catalog Migration Hazard:** `3.12` writes a catalog record (`catalog/v3/snapshot` and `catalog/v3/logs/`) that `3.11.x` cannot parse. Stopping all nodes and backing up both `catalog/` (plus legacy `_catalog_checkpoint` if initialized pre-`3.4`) and data files together is mandatory — restoring _only_ a pre-upgrade catalog against post-upgrade data files can cause queries on a newly created table to return rows from a different table.
- **WAL & Compaction Edge Cases Fixed in `3.12.3+`:** Recent release notes fixed expired rows leaking from Parquet files straddling retention cutoffs (`v3.12.3`), duplicate `--node-id` processes silently overwriting each other's WAL files, nodes skipping unreadable WALs at startup, the 1,000 pending row-delete cap mistakenly counting completed deletes, infinite compaction retries when merge inputs exceeded `--file-cache-size`, and Gen1 files being permanently skipped after failed compaction cycles.
- **Single-Node Home License Deadlock (`3.11.4`–`3.11.5`, fixed `3.12.1`):** Ungraceful container crash-loops left stale node registrations that prevented single-node Enterprise Home instances from restarting until cleared via a temporary `query`-mode container or upgrading to `3.12.1`.

## 5. Comparison & Concrete Relevance to `developing-today/code`

- **vs. QuestDB 9–10, VictoriaMetrics/VictoriaLogs, GreptimeDB & DuckLake on R2:**
  - **InfluxDB 3 Core** excels as a zero-dependency Rust edge collector with sub-10ms recent-window SQL/InfluxQL queries, direct Parquet persistence to Cloudflare R2/GCS, and embedded Python triggers — _provided_ long-horizon compaction and multi-node HA are not required in FOSS.
  - Because **compaction, HA, and RBAC are closed-source Enterprise features**, commercial production telemetry for **`fleet`** on Talos Linux + Cloudflare R2 is better anchored on **VictoriaMetrics / VictoriaLogs**, **ClickHouse**, or **DuckDB / DuckLake on R2** (with **QuestDB** for ultra-low-latency ingest), reserving InfluxDB 3 Core for short-retention edge buffers whose Parquet files are read downstream by DuckDB/DataFusion, and Enterprise Home strictly for non-commercial homelab experiments.
- **Cross-Platform / Wasm / Android:** InfluxDB 3 is a server/edge binary (Docker/Deb/RPM/tarball) with Arrow Flight and HTTP v3 APIs; mobile/Wasm clients (`id`, `launchpad`) interact only via HTTP line-protocol writes or Arrow Flight/SQL gateways rather than embedding the engine.

## 6. Sibling Catalog Cross-Links

- [QuestDB 9.0–10.0 Time-Series, Arrow/Parquet & Enterprise Tiering](questdb-90-to-100-2025-2026-zero-gc-java-rust-time-series-qwp-arrow-parquet-bloom-filters-enterprise-tiered-storage-boundary-and-vs-clickhouse-timescaledb-victoriametrics-for-fleet-and-atlas-2026.md)
- [VictoriaLogs 1.57, VictoriaTraces & GreptimeDB 1.33–1.40](victorialogs-157-victoriatraces-and-greptimedb-133-140-beta-2025-2026-high-cardinality-observability-vs-loki-and-clickhouse-on-talos-and-r2-2026.md)
- [Prometheus 3.0–3.16 vs. VictoriaMetrics v1.158 & Mimir on Talos](prometheus-30-to-316-native-histograms-utf8-remote-write-20-and-otlp-vs-victoriametrics-v1158-and-mimir-on-talos-2026.md)
- [ClickHouse 25.8–26.12 & SharedMergeTree FOSS Boundary](clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md)
- [DuckDB 2.0 LTS & DuckLake 1.1 on Cloudflare R2](duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md)
- [Cloudflare R2 2025–2027 Pricing & Data Catalog Economics](cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md)

## 7. Primary Sources & Citations

- [GitHub — `influxdata/influxdb` (InfluxDB 3 Core, MIT/Apache-2.0)](https://github.com/influxdata/influxdb) (Verified fact: license, Core GA Apr 2025, query languages, crate layout)
- [Architecture Overview of InfluxDB 3 (Oct 5, 2026)](https://www.influxdata.com/learn/architecture-overview-of-influxdb-3/) (Verified fact: FDAP stack, 1s WAL flush, 900-file buffer, 10m Core Parquet vs. 10s Enterprise persistence, unlimited tag cardinality)
- [InfluxDB 3 Core Release Notes (`3.12` / `3.12.3+`)](https://docs.influxdata.com/influxdb3/core/release-notes/) (Verified fact: retention cutoff, WAL overwrite, 1,000-delete limit, compaction/file-cache fixes)
- [Upgrade InfluxDB 3 Core (`3.12` Catalog Rollback Warning)](https://docs.influxdata.com/influxdb3/core/admin/upgrade/) (Verified fact: `3.12` catalog incompatibility with `3.11.x`, DataFusion 52.5, distributed compaction beta, GA RBAC)
- [InfluxDB 3 Enterprise Processing Engine Reference](https://docs.influxdata.com/influxdb3/enterprise/reference/processing-engine/) (Verified fact: embedded Python VM, WAL/cron/HTTP triggers, Last/Distinct cache integration)
- [InfluxDB 3 Core & Enterprise GA Blog (Updated Sep 30, 2026)](https://www.influxdata.com/blog/influxdb-3-oss-ga/) (Verified fact: Core vs. Enterprise feature boundary, 2-core free Home tier, 5/100 DB & 2k/10k table defaults)
- [Q2 2026 Product Updates (`3.9`–`3.10` & Explorer `1.9`)](https://www.influxdata.com/blog/whats-new-in-influxdb-telegraf-q2-2026-product-updates/) (Verified fact: backup/restore, row deletes, Parquet bulk import, Flux-to-SQL converter beta)
- [InfluxData Community — Single-Node Home License Stale Registration (`3.11.4`–`3.12.1`)](https://community.influxdata.com/t/single-node-influxdb-3-enterprise-home-license-stuck-on-stale-node-registration/58732) (Community report: crash-loop registration deadlock and `3.12.1` fix)
