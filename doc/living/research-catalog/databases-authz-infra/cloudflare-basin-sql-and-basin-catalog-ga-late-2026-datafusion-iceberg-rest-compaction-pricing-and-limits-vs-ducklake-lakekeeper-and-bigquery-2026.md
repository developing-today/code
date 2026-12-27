# Cloudflare Basin SQL & Basin Catalog GA (Late 2026): Distributed Apache DataFusion Pruning, Managed Iceberg REST Compaction, $2.50/TB Compressed Pricing & Limits vs. DuckLake, Lakekeeper, and BigQuery

- **Catalog Lane:** Databases, AuthZ & Infra (`research-library-lane4-b126-v1`)
- **Status:** Living research reference (late-December 2026 audit)
- **Tracking:** `Refs #20785`
- **Scope:** Architecture, SQL dialect, table-maintenance mechanics, billing math (including the January/March 2027 R2 Standard storage rate increase), failure modes, and comparative trade-offs of **Cloudflare Basin SQL** (formerly R2 SQL) and **Cloudflare Basin Catalog** (formerly R2 Data Catalog) following their **October 1, 2026 General Availability** and December 2026 documentation updates, evaluated for `developing-today/code` (`fleet`, `launchpad`, `atlas`, and `id`).

## Executive Summary

Cloudflare promoted its end-to-end object-storage analytics stack from beta ("Cloudflare Data Platform") to General Availability on **October 1, 2026** under the unified **Cloudflare Basin** brand ([Basin GA Changelog](https://developers.cloudflare.com/changelog/post/2026-10-01-basin-ga/)). While ingestion via **Basin Pipelines** is covered separately in [Cloudflare Basin Pipelines GA](./cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md), the storage-catalog and query halves—**Basin Catalog** and **Basin SQL**—introduce a distinct zero-egress lakehouse model with sharp operational boundaries:

1. **Basin Catalog is a managed Apache Iceberg REST catalog embedded directly inside an R2 bucket.** Any Iceberg REST client (DuckDB, Polars, PyIceberg, Apache Spark, Trino, StarRocks, Snowflake, ClickHouse, or Basin SQL) can read and write the same Parquet-backed Iceberg tables over R2 with **\$0 egress fees** ([Basin Catalog Docs](https://developers.cloudflare.com/basin-catalog/)). Automated table maintenance now covers **binpacking compaction** (64 MB–512 MB target file size, default 128 MB) and **snapshot expiration** (free of maintenance surcharge, default 30 days / retain last 5 snapshots), but **does not clean up orphaned files** that were never referenced by a snapshot ([Basin Catalog Table Maintenance](https://developers.cloudflare.com/basin-catalog/table-maintenance/)).
2. **Basin SQL is a read-only, serverless distributed Apache DataFusion (Rust) query engine over Basin Catalog tables.** A pipelined Query Planner prunes Iceberg metadata JSON, manifest lists, manifest column-level min/max statistics, and Parquet row groups before dispatching byte-range reads across Cloudflare's edge network ([R2 SQL Architecture Deep Dive](https://blog.cloudflare.com/r2-sql-deep-dive/)). By December 2026, Basin SQL supports multi-table `JOIN`s (`INNER`, `LEFT`, `RIGHT`, `FULL OUTER`, `CROSS`), CTEs, window functions + `QUALIFY`, `GROUPING SETS`/`ROLLUP`/`CUBE`, exact and approximate aggregates, and automatic table statistics (`SET stats.enabled = true`, capped at 100 GB per-table snapshot) ([Basin SQL Reference](https://developers.cloudflare.com/basin-sql/sql-reference/), [Limitations & Best Practices](https://developers.cloudflare.com/basin-sql/reference/limitations-best-practices/)).
3. **Compressed-byte scan pricing (\$2.50/TB) undercuts AWS Athena (\$5.00/TB) and BigQuery on-demand (\$6.25/TB), but total cost depends on compaction, minimum query increments, and the 2027 R2 storage rate.** Billing went live on non-enterprise accounts on **August 3, 2026** at **\$0.0025/GB (\$2.50/TB)** of compressed Parquet bytes read (10 GB/month free, **10 MB minimum per query**; failed queries and `EXPLAIN`/`SHOW`/`DESCRIBE` are not billed scan fees) ([Basin SQL Changelog](https://developers.cloudflare.com/changelog/product/basin-sql/), [Basin SQL Pricing](https://developers.cloudflare.com/basin-sql/platform/pricing/)). Combined with **Basin Catalog** (\$9.00/M catalog ops after 1M free; compaction \$0.005/GB + \$2.00/M objects after 10 GB / 1M objects free) and the **R2 Standard storage increase** from \$0.015 to **\$0.0185/GB-month** (effective January 1, 2027 for new PAYG, March 15, 2027 for existing PAYG), storage dominates steady-state lakehouse spend while small-file churn dominates compaction spend ([Basin Catalog Pricing](https://developers.cloudflare.com/basin-catalog/platform/pricing/), [R2 Pricing Update](https://developers.cloudflare.com/changelog/product/r2/)).
4. **Hard read-only and SQL-dialect boundaries mean Basin SQL is an analytical query layer, not a warehouse or OLTP replacement.** Basin SQL rejects `INSERT`/`UPDATE`/`DELETE`, named `WINDOW` clauses, `UNNEST`/`PIVOT`/`UNPIVOT`, `LATERAL` derived tables, parenthesized nested joins, `NOT IN` on nullable columns, and non-Parquet data files; pre-execution memory estimation rejects oversized scans with HTTP `400`, default `LIMIT` silently caps results at `500`, and `now()`/`current_time()` are quantized to `10 ms` UTC ([Limitations & Best Practices](https://developers.cloudflare.com/basin-sql/reference/limitations-best-practices/)).

## Evolution & Timeline (April 2025 – December 2026)

| Date | Milestone | Verified Details |
| :--- | :--- | :--- |
| **Apr 2025** | R2 Data Catalog Open Beta | Managed Apache Iceberg REST catalog launched on R2 buckets; early DuckDB native support ([Cloudflare Data Platform Blog](https://blog.cloudflare.com/cloudflare-data-platform/)). |
| **Sep 25, 2025** | Cloudflare Data Platform + R2 SQL Open Beta | Announced R2 SQL (distributed Apache DataFusion query engine) and small-file compaction for R2 Data Catalog ([R2 SQL Deep Dive](https://blog.cloudflare.com/r2-sql-deep-dive/)). |
| **Mar – Jun 2026** | Analytical SQL Expansion | Added approximate aggregates (Mar 23, 2026), multi-table `JOIN`s, subqueries, and CTEs (May 15, 2026), dedicated dashboard + snapshot expiration metrics (May 28, 2026), and window functions, `QUALIFY`, `DISTINCT ON`, set ops, and `GROUPING SETS`/`ROLLUP`/`CUBE` (Jun 22, 2026) ([Basin SQL Changelog](https://developers.cloudflare.com/changelog/product/basin-sql/), [R2 Catalog Dashboard](https://developers.cloudflare.com/changelog/post/2026-05-28-r2-data-catalog-dashboard/)). |
| **Jul 8, 2026** | Dashboard SQL Editor & `EXPLAIN` | Added browser query editor with namespace/table explorer, per-query stats, exports, and `EXPLAIN` plans ([Dashboard SQL Changelog](https://developers.cloudflare.com/changelog/post/2026-07-08-query-r2-sql-from-dashboard/)). |
| **Aug 3, 2026** | R2 SQL Billing Enabled | Non-enterprise accounts began billing at \$0.0025/GB (\$2.50/TB) compressed scanned with 10 GB/mo free and 10 MB per-query floor ([Basin SQL Changelog](https://developers.cloudflare.com/changelog/product/basin-sql/)). |
| **Oct 1, 2026** | Cloudflare Basin GA Rebrand | Rebranded R2 Data Catalog -> **Basin Catalog**, R2 SQL -> **Basin SQL**, and Pipelines -> **Basin Pipelines** at GA; legacy R2 Data Catalog / R2 SQL configurations remain functional but are slated for deprecation over time ([Basin GA Changelog](https://developers.cloudflare.com/changelog/post/2026-10-01-basin-ga/)). |
| **Dec 8–15, 2026** | 2027 R2 Pricing & SQL/Stats Refinements | Pricing docs updated for \$0.0185/GB-month R2 Standard storage (effective Jan 1 / Mar 15, 2027); SQL reference documents `SET stats.enabled = true` (100 GB snapshot cap) and Dec 15 limitation list ([Basin SQL Pricing](https://developers.cloudflare.com/basin-sql/platform/pricing/), [SQL Reference](https://developers.cloudflare.com/basin-sql/sql-reference/)). |

## Architecture Deep Dive

### 1. Basin SQL: Two-Phase Pipelined Pruning + Distributed Apache DataFusion

Basin SQL separates query execution into a **Query Planner** and a **Distributed Query Execution** tier running on Cloudflare's global network alongside R2 ([R2 SQL Deep Dive](https://blog.cloudflare.com/r2-sql-deep-dive/)):

1. **Four-Layer Metadata Pruning:**
   - **Table metadata JSON:** Fetched from Basin Catalog to resolve the active schema, partition spec, and latest snapshot ID.
   - **Manifest list pruning:** Discards entire manifest groups whose partition bounds cannot satisfy `WHERE` predicates.
   - **Manifest file pruning:** Uses Parquet column-level `min`/`max` statistics stored inside Iceberg manifest entries to skip whole Parquet data files before opening them.
   - **Parquet row-group pruning:** Reads Parquet footers and issues targeted byte-range reads only for qualifying row groups.
2. **Streaming (Non-Monolithic) Planning & Early Termination:** For tables with millions of files, loading all metadata before scanning would stall tail latency. Basin SQL pipelines metadata traversal with worker execution and halts the pipeline early once `LIMIT` is satisfied ([R2 SQL Deep Dive](https://blog.cloudflare.com/r2-sql-deep-dive/)).
3. **Apache DataFusion (Rust) Worker Execution:** Each query worker runs **Apache DataFusion** (Rust) over independent partition streams, giving vectorized columnar execution without JVM startup latency.
4. **Automatic Table Statistics (`SET stats.enabled = true`):** Warehouse-level statistics persist across queries and guide join strategy selection and memory budgeting. Key operational facts (verified Dec 15, 2026):
   - Requires Basin Catalog **compaction enabled**.
   - Currently capped at **100 GB per-table snapshot**.
   - Append-only tables run a full scan on initial stats generation and incremental scans on newly added files thereafter; tables with **updates or deletes** trigger a **full table scan on every stats refresh**.
   - **\$0 Basin SQL surcharge** for stats generation, though standard R2 Class B read charges still apply ([Basin SQL Reference](https://developers.cloudflare.com/basin-sql/sql-reference/)).

### 2. Basin Catalog: Managed Iceberg REST & Automated Maintenance

Enabling Basin Catalog on an R2 bucket exposes a standard **Apache Iceberg REST Catalog** endpoint (`Catalog URI` + `Warehouse name`), authenticated via Cloudflare API tokens with R2/Catalog permissions ([Manage Catalogs](https://developers.cloudflare.com/basin-catalog/manage-catalogs/)).

- **Automatic Compaction (Binpacking Only):** Combines small Parquet files into larger files prefixed `compacted-` under `/data/` to reduce planning overhead and improve compression ratios. Configurable target file size ranges from **64 MB minimum to 512 MB maximum** (default **128 MB**; Cloudflare recommends 64–128 MB for latency-sensitive queries, 128–256 MB for streaming ingest, and 256–512 MB for heavy OLAP scans) ([Table Maintenance](https://developers.cloudflare.com/basin-catalog/table-maintenance/)). Compaction is **binpacking-only** as of late 2026; Cloudflare notes that sort or Z-order compaction may be priced separately in the future ([Basin Catalog Pricing](https://developers.cloudflare.com/basin-catalog/platform/pricing/)).
- **Automatic Snapshot Expiration:** Configured via `--older-than-days` (default `30` days) and `--retain-last` (default `5` snapshots). Expires old metadata snapshots and deletes their unreferenced data files at **\$0 maintenance surcharge** (standard R2/Catalog ops apply). Crucially, **orphaned files never referenced by a snapshot are not cleaned up** ([Table Maintenance](https://developers.cloudflare.com/basin-catalog/table-maintenance/)).
- **Maintenance Queue Backpressure:** Automated maintenance queueing surfaces explicit error codes `40903` (maintenance executor conflict) and `42901` (daily accepted-request limit reached) ([Table Maintenance](https://developers.cloudflare.com/basin-catalog/table-maintenance/)).
- **Built-In Observability:** The Basin Catalog dashboard exposes five native metrics charts per catalog: bytes compacted, files compacted, catalog requests, storage size, and snapshots expired ([R2 Catalog Dashboard](https://developers.cloudflare.com/changelog/post/2026-05-28-r2-data-catalog-dashboard/)).

## Pricing & Total-Cost Math (Including 2027 R2 Rate Shift)

Cross-referencing [Basin SQL Pricing](https://developers.cloudflare.com/basin-sql/platform/pricing/), [Basin Catalog Pricing](https://developers.cloudflare.com/basin-catalog/platform/pricing/), and [R2 Pricing Update](https://developers.cloudflare.com/changelog/product/r2/) (see also [Cloudflare R2 2025–2027 Pricing Shift](./cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md)):

| Billing Dimension | Monthly Included Tier | Overage Rate | Key Billing Mechanics |
| :--- | :--- | :--- | :--- |
| **Basin SQL (Data Scanned)** | 10 GB / month | **\$0.0025 / GB (\$2.50 / TB)** | Measured on **compressed** Parquet bytes read from R2; **10 MB minimum per query**; failed queries & `EXPLAIN`/`SHOW`/`DESCRIBE` are \$0 scan. |
| **Basin Catalog (Operations)** | 1,000,000 ops / month | **\$9.00 / million ops** | REST metadata calls (create table, get metadata, list tables, update properties). |
| **Basin Catalog (Compaction Data)** | 10 GB / month | **\$0.005 / GB processed** | Billed only when compaction is enabled; covers binpacking reads + rewrites. |
| **Basin Catalog (Compaction Objects)** | 1,000,000 objects / month | **\$2.00 / million objects** | High-frequency tiny-file writes can spike object counts if pipeline `--roll-interval` is too aggressive. |
| **Basin Catalog (Snapshot Expiration)** | Unlimited | **\$0.00** | No maintenance surcharge (standard R2/Catalog ops still apply). |
| **R2 Standard Storage (2027 Rate)** | 10 GB-month | **\$0.0185 / GB-month** | Up from \$0.015 effective Jan 1, 2027 (new PAYG) / Mar 15, 2027 (existing PAYG); **\$0 egress**. |
| **R2 Class A / Class B Ops** | 1M Class A / 10M Class B | \$4.50/M Class A; \$0.36/M Class B | Basin SQL file reads also count as R2 Class B operations. |

### Worked Monthly Cost Scenarios (Verified Official Math + Threshold Analysis)

1. **Small Ad-Hoc Analytics (500 GB Parquet, 50 GB/mo scanned, minimal ops):**
   - R2 Storage: `490 GB × $0.0185` = **\$9.07** (was \$7.35 at \$0.015/GB-mo)
   - Basin SQL: `40 GB × $0.0025` = **\$0.10**
   - **Total: \$9.17/month** (zero egress; queries are ~1% of the bill).
2. **Medium Analytics Warehouse (10 TB Parquet, 50 TB/mo scanned, 2M catalog ops, 500 GB compacted):**
   - R2 Storage: `9,990 GB × $0.0185` = **\$184.82**
   - Basin SQL: `49,990 GB × $0.0025` = **\$124.98**
   - Basin Catalog Ops: `1M × $9.00` = **\$9.00**
   - Compaction Data: `490 GB × $0.005` = **\$2.45**
   - **Total: ~\$321.25/month** (compare ~\$250 for AWS Athena scans alone at \$5/TB or ~\$312.50 for BigQuery on-demand scans alone at \$6.25/TB *before* storage and cross-cloud egress).
3. **High-Throughput Streaming Ingest (20 MB/s ≈ 50,625 GB/mo, 347k catalog ops, 50,625 GB compacted across 43,200 files):**
   - R2 Storage (1 month retention): `50,615 GB × $0.0185` = **\$936.38**
   - Compaction Data: `50,615 GB × $0.005` = **\$253.08** (objects under 1M free tier)
   - **Total (Catalog + Storage): \$1,189.46/month** (excludes Basin Pipelines SQL/Sink ingest charges if ingested via Pipelines rather than direct Iceberg writes).
4. **Decision Threshold — Many Tiny Point Queries:** Because every Basin SQL query carries a **10 MB billing floor** (\$0.000025/query), 1,000,000 tiny dashboard probes scanning 100 KB each bill for **10 TB (\$25.00)** in Basin SQL plus R2 Class B reads—making **DuckDB/DuckLake on a warm worker** or **ClickHouse** cheaper and faster for high-QPS sub-second serving.

## Trade-Offs, Failure Modes & Gotchas

- **Silent `LIMIT 500` Default:** Omitting `LIMIT` returns at most 500 rows ([SQL Reference](https://developers.cloudflare.com/basin-sql/sql-reference/)). Automated exporters or pagination jobs that omit explicit `ORDER BY <unique_col> LIMIT N OFFSET M` will silently truncate datasets.
- **Pre-Execution Memory Gate (`400` Rejection) & Multi-Way Join Timeouts:** Basin SQL estimates memory before running and rejects oversized unpruned scans with HTTP `400`; joining 3+ large tables without selective `WHERE` filters or running exact `COUNT(DISTINCT)` on high-cardinality columns can time out. Mitigate by enabling `SET stats.enabled = true`, using `approx_distinct` / `approx_median` / `approx_percentile_cont`, and flattening nested joins (`FROM t1 JOIN t2 ... JOIN t3 ...` instead of `FROM (t1 JOIN t2) JOIN t3`) ([Limitations & Best Practices](https://developers.cloudflare.com/basin-sql/reference/limitations-best-practices/)).
- **Nullable `NOT IN` & Dialect Gaps:** `NOT IN` subqueries on nullable columns are rejected (rewrite as `NOT EXISTS`). Named `WINDOW w AS (...)`, `UNNEST`, `PIVOT`/`UNPIVOT`, `LATERAL`, and wildcard modifiers (`SELECT * EXCLUDE (...)`) are unsupported; JSON scalar functions fail above **16 MiB** per document; `now()`/`current_time()` quantize to **10 ms UTC**.
- **Read-Only Query Engine & Parquet-Only Lock:** Neither Basin SQL nor Basin Catalog compaction supports Avro/ORC data files, and Basin SQL cannot run `INSERT`/`UPDATE`/`DELETE`/`MERGE`. Writes must come from Basin Pipelines, PyIceberg, DuckDB, Spark, or a Rust `iceberg-rust` writer.
- **Orphan File Leaks & Update-Heavy Stats Cost:** Failed external writers or aborted transactions can leave unreferenced Parquet objects in R2 that Basin Catalog snapshot expiration will **never** garbage-collect; periodic orphan sweeps via PyIceberg/Spark remain necessary. Likewise, tables with row-level updates/deletes force full-table scans on every `stats.enabled` refresh.
- **Iceberg v3 Status (Explicit Uncertainty):** Cloudflare's December 2026 Basin Catalog and Basin SQL docs confirm Apache Iceberg REST catalog compliance and Parquet-only files, but do **not** yet document GA support for Apache Iceberg v3 deletion vectors, `variant`, or row lineage in Basin SQL; treat Basin SQL as targeting standard Iceberg v2 Parquet tables until explicitly verified against live table upgrades.

## Comparative Matrix: Basin SQL + Catalog vs. Peer Lakehouse Options

| Dimension | Cloudflare Basin SQL + Basin Catalog (GA, Oct–Dec 2026) | DuckLake 1.1 + DuckDB 2.0 on R2 | Lakekeeper 0.15 / Polaris 1.9 on Talos + R2 | Google BigQuery (Iceberg / On-Demand) | ClickHouse 26.x on Talos / S3-R2 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Architecture** | Managed Iceberg REST in R2 + serverless DataFusion SQL | SQL DB (Postgres/SQLite) metadata + Parquet on R2 | Self-hosted Rust/Java Iceberg REST + external engines | Fully managed GCP warehouse + BigLake/Iceberg | Self-hosted or Cloud columnar OLAP engine |
| **Query Pricing** | **\$2.50/TB** compressed (10 MB min, 10 GB free, \$0 egress) | Compute-only (your Worker/VM/laptop); \$0 query fee | Compute-only (DuckDB/Spark/Trino/ClickHouse) | \$6.25/TB on-demand (10 MB min) or slot reservations | Node compute/RAM (no per-TB scan fee) |
| **DML / Writes** | Read-only SQL; writes via Pipelines or external Iceberg clients | Full SQL `INSERT`/`UPDATE`/`DELETE`/transactions | Via Iceberg engines (credential vending + OpenFGA) | Full SQL DML, streaming, Iceberg + BigQuery Graph | Fast streaming inserts, mutations, MergeTree |
| **Maintenance** | Managed binpack compaction + free snapshot expiry (no orphan GC) | SQL-native lightweight snapshots; manual/scheduled compact | External compaction jobs (Spark/Trino/custom) | Fully managed automatic clustering/compaction | Background MergeTree merges + TTL |
| **Best Fit** | Zero-ops edge analytics over R2 Iceberg with \$0 egress | Low-cost, single-binary/Wasm lakehouse with SQL DML | Strict self-hosted AuthZ (OpenFGA) + multi-engine | Petabyte enterprise BI, ISO GQL graph, GCP gravity | High-QPS sub-second dashboards & high-cardinality logs |

Related comparisons in this catalog: [DuckDB 2.0 LTS & DuckLake 1.1 on R2](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md), [Lakekeeper 0.15 & Apache Polaris 1.9](./lakekeeper-0153-rust-openfga-and-apache-polaris-191-2025-2026-iceberg-rest-catalogs-credential-vending-remote-signing-and-r2-gcs-vs-ducklake-for-fleet-and-atlas-2026.md), [Google Cloud BigQuery Graph & Iceberg](./google-cloud-bigquery-graph-ga-iso-gql-borderless-iceberg-and-spanner-graph-federation-for-atlas-2026.md), and [ClickHouse 25.8–26.12 Iceberg & Vortex](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md).

## Cross-Platform, Wasm & Android Implications

- **Browser / Edge / Wasm:** Basin SQL is invoked over HTTPS/API (or `npx wrangler basin sql query`), making it immediately usable from Cloudflare Workers, web dashboards, or thin Wasm clients without shipping an analytical engine. Meanwhile, because Basin Catalog speaks standard **Iceberg REST** over zero-egress R2, **DuckDB-Wasm** in the browser or a local CLI can attach directly to the same R2 Parquet tables for interactive sub-second slicing when 10 MB-per-query Basin SQL billing or HTTP round-trips are undesirable.
- **Android / Local-First (`id`):** Mobile clients should never hold direct Basin Catalog admin/compaction tokens. Instead, edge Workers can ingest telemetry into Basin Pipelines/Catalog and serve pre-aggregated or cached Basin SQL query results to `id` clients, keeping Android binaries free of heavy Iceberg/Parquet runtimes.

## Concrete Relevance to `developing-today/code`

1. **`fleet` (Telemetry, Build/CI Analytics & Cost Control):** Pair **Basin Pipelines** (for edge/Worker/Logpush ingest) with **Basin Catalog** (compaction target `128 MB`, snapshot retention `14d` / `retain-last 10`) and **Basin SQL** for ad-hoc operational queries. Because `fleet` already runs R2 for Nix binary cache and object storage, adding Basin SQL avoids standing up a dedicated ClickHouse or Trino cluster for low-QPS analytics while staying under ~\$10–\$20/month at sub-TB scale.
2. **`launchpad` (App Analytics & Multi-Engine Escape Hatch):** Using Basin Catalog as the canonical Iceberg REST catalog on R2 guarantees that `launchpad` can run cheap serverless SQL via Basin SQL today and seamlessly attach **DuckDB 2.0**, **Polars**, or **Talos-hosted ClickHouse/Spark** tomorrow with **\$0 R2 egress** if query concurrency exceeds Basin SQL's 10 MB-minimum or read-only limits.
3. **`atlas` (Batch Corpus Indexing & Offline Graph/Vector Feeds):** `atlas` batch jobs running on Talos or GCP can write Parquet outputs into Basin Catalog tables (via PyIceberg/DuckDB) and run ad-hoc validation/profiling queries via Basin SQL (`approx_distinct`, `PERCENTILE_CONT`, `QUALIFY`), while keeping heavy graph/vector serving in dedicated engines (Spanner Graph, Qdrant, LanceDB, or DuckLake) and scheduling a periodic orphan-file cleanup job against R2.
4. **Migration Hygiene:** Any existing scripts or Terraform/OpenTofu/Wrangler definitions using `r2 bucket catalog` or `r2 sql` should migrate to the GA `wrangler basin catalog` and `wrangler basin sql` commands before Cloudflare deprecates the legacy beta aliases.

## Primary Sources & Verification Notes

- **Verified Facts (Official Cloudflare GA & Dec 2026 Docs):**
  - [Cloudflare Basin GA Announcement (Oct 1, 2026)](https://developers.cloudflare.com/changelog/post/2026-10-01-basin-ga/)
  - [Basin Catalog Overview (Oct 1, 2026)](https://developers.cloudflare.com/basin-catalog/)
  - [Basin Catalog Table Maintenance (Oct 1, 2026)](https://developers.cloudflare.com/basin-catalog/table-maintenance/)
  - [Basin Catalog Manage Catalogs (Dec 15, 2026)](https://developers.cloudflare.com/basin-catalog/manage-catalogs/)
  - [Basin Catalog Pricing (Dec 8, 2026)](https://developers.cloudflare.com/basin-catalog/platform/pricing/)
  - [Basin SQL Overview (Oct 1, 2026)](https://developers.cloudflare.com/basin-sql/)
  - [Basin SQL Pricing (Dec 8, 2026)](https://developers.cloudflare.com/basin-sql/platform/pricing/)
  - [Basin SQL Reference (Dec 15, 2026)](https://developers.cloudflare.com/basin-sql/sql-reference/)
  - [Basin SQL Limitations & Best Practices (Dec 15, 2026)](https://developers.cloudflare.com/basin-sql/reference/limitations-best-practices/)
  - [Basin SQL Changelog (Mar–Oct 2026)](https://developers.cloudflare.com/changelog/product/basin-sql/)
  - [R2 Changelog — 2027 Pricing Update (Dec 8, 2026)](https://developers.cloudflare.com/changelog/product/r2/)
  - [R2 SQL Architecture Deep Dive (Sep 25, 2025)](https://blog.cloudflare.com/r2-sql-deep-dive/)
  - [Cloudflare Data Platform Announcement (Sep 25, 2025)](https://blog.cloudflare.com/cloudflare-data-platform/)
  - [Apache Iceberg Table Specification (v1–v3)](https://iceberg.apache.org/spec/)
- **Vendor Claims vs. Open Gaps:** Cloudflare's "petabyte-scale queries in seconds" claim and future sort/Z-order compaction plans are vendor statements; real-world tail latency on multi-way joins and tables exceeding 100 GB (above the current `stats.enabled` cap) should be benchmarked on representative `fleet`/`launchpad` datasets before committing high-concurrency workloads.
