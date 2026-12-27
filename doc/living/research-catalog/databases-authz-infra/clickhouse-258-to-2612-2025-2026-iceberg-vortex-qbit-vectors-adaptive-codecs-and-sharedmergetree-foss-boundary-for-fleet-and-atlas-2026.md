# ClickHouse (`25.8`–`26.12`, 2025–2026): Iceberg/Vortex Lakehouse, `QBit` Vectors, Adaptive Codecs, `SELECT STREAM` & the `SharedMergeTree` FOSS Boundary for `Fleet` & `Atlas`

- **Status**: `r2` (Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md)
  - [cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md](./cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md)
  - [apache-paimon-10-lsm-streaming-lakehouse-vs-iceberg-v3-hudi-10-and-ducklake-2026.md](./apache-paimon-10-lsm-streaming-lakehouse-vs-iceberg-v3-hudi-10-and-ducklake-2026.md)
  - [slatedb-012-to-0181-2026-object-storage-lsm-tree-writer-fencing-distributed-compaction-mirror-and-r2-economics-for-fleet-and-id-2026.md](./slatedb-012-to-0181-2026-object-storage-lsm-tree-writer-fencing-distributed-compaction-mirror-and-r2-economics-for-fleet-and-id-2026.md)
  - [postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md)
  - [garage-v26-vs-rustfs-versitygw-and-cloudflare-r2-for-homelab-and-fleet-object-storage-2026.md](./garage-v26-vs-rustfs-versitygw-and-cloudflare-r2-for-homelab-and-fleet-object-storage-2026.md)

## 1. Architecture & 2025–2026 Evolution (`25.8` -> `26.12`)

**ClickHouse** (core OSS licensed under **Apache-2.0**, celebrating 10 years open source on June 15, 2026; C++20 columnar OLAP engine plus `chDB` in-process library) evolved rapidly between mid-2025 and December 2026 from a single-engine `MergeTree` analytics server into a unified **real-time OLAP, streaming, vector-search, and open-lakehouse query engine** ([ClickHouse 10 Years OSS](https://clickhouse.com/blog/what-a-difference-10-years-of-open-source-makes), [ClickHouse 2026 OSS Changelog](https://clickhouse.com/docs/resources/changelogs/oss/2026)).

Key verified release milestones from `25.8` through `26.12` (Dec 17, 2026):

- **Data Lake & Native Parquet (`25.3`–`25.9`, 2025)**:
  - Expanded open-catalog support across **Iceberg REST Catalog**, **Apache Polaris**, **Unity Catalog**, **AWS Glue**, and **Microsoft OneLake**, with Iceberg snapshot time travel (`25.4`) and JSON-in-Parquet (`25.6`).
  - **`25.8`** introduced **Parallel Replicas** for distributed lake queries and a **new native Parquet reader** with page-level parallelism that removed the extra Arrow translation layer—delivering **1.8x faster reads on average across ClickBench** ([ClickHouse Is Data Lake Ready](https://clickhouse.com/blog/clickhouse-is-data-lake-ready)).
- **`26.6` (Jun 2026 — Streaming, MPP & Geospatial)**:
  - Added **continuous streaming queries (`SELECT STREAM`)** over `MergeTree` tables, **multi-stage distributed execution** (worker-to-worker intermediate exchange like MPP engines to eliminate coordinator bottlenecks), **`EXPLAIN WHATIF`** (evaluating hypothetical skip indexes and expected skip ratios before materializing them), and SQL-native **GeoJSON** + **Mapbox Vector Tiles (MVT)** ([CHOps 26.6 Deep Dive](https://www.ch-ops.io/blog/clickhouse-266-deep-dive)).
- **`26.7` (Aug 6, 2026 — `QBit` Bit-Plane Vectors, RaBitQ & `EXPLAIN ANALYZE`)**:
  - Shipped the **`QBit`** bit-plane vector column type with flexible `Int8` quantization (`L2DistanceTransposed(vec, target, bits)`) and **strided dimension storage** (`QBit(Int8, 1024, 256)`), letting each query dial both bit precision and dimension count at runtime (~99–99.5% recall at 8 bits, progressive I/O savings at lower precision).
  - Added **`randomHadamardTransform`** for low-cost rotation before quantization and **`CODEC(Quantized('rabitq', 384))`** (storing a compact quantized companion alongside full-precision `BFloat16` vectors for automatic two-stage approximate scan + exact rescoring without query rewrites).
  - Added `optimize_aggregation_in_order_limit` streaming early-termination for `GROUP BY ... ORDER BY ... LIMIT`, right-side JOIN pruning, packed hash-table row references, `DPsub` join ordering (`dpsub,greedy`), position-aware phrase search, and **`EXPLAIN ANALYZE`** ([ClickHouse Release 26.7](https://clickhouse.com/blog/clickhouse-release-26-07)).
- **`26.10` (Oct/Nov 2026 — Dynamic Top-K Filtering & Disk Spill)**:
  - Introduced Top-K dynamic filtering for `GROUP BY` (reading ~94% fewer rows in release benchmarks), **`IN` subqueries spilling to disk** (cutting peak memory by ~98%, from ~129 MiB to 2.54 MiB in the release benchmark), quotas on inserted rows, and native `FORMAT SQLite` output ([ClickHouse Release 26.10](https://clickhouse.com/blog/clickhouse-release-26-10)).
- **`26.11` (Nov 24 / Dec 4, 2026 — Vortex Format & `INSERT ... RETURNING`)**:
  - Added read/write support for **Vortex** (open-source columnar format designed for fast scans, random access, and compression), **`INSERT ... RETURNING`**, experimental `SHUFFLE` clause, quotas over arbitrary `system.events` profile counters, and WGS84 spheroid geospatial functions (`lengthSpheroid`) ([ClickHouse Release 26.11](https://clickhouse.com/blog/clickhouse-release-26-11)).
- **`26.12` (Dec 17, 2026 — Adaptive Codec Selection & `LIMIT BY` Spill)**:
  - Enabled **Adaptive Codec Selection** by default during merges (testing candidate codecs per column and keeping the smallest: a 3M-row table shrank from 70 MiB in `26.11` to **35.5 MiB** with zero manual `CODEC` annotations; TPC-H SF10 shrank 2.40 GiB -> 2.16 GiB and sped up 3.7s -> 2.7s).
  - Added three experimental codecs: **`Wallaby`** (lossless float: ~20% smaller than PCO and ~59% smaller than ALP across 49 real columns), **`MinLZ`** (`MinLZ(1)` 11% smaller than LZ4; levels 4–7 near ZSTD size with ~2x faster decompression), and **`MISA77`** (write-once/read-many cold storage: ~10 GB/s single-core decompression, ~7x slower inserts, designed for `TTL ... RECOMPRESS`).
  - Added implicit `-Merge` / `merge()` + `intersectAggregations` for `AggregatingMergeTree`, and **`LIMIT BY` disk spilling** (`max_bytes_ratio_before_external_limit_by`, completing a 17.6M-user query in 0.4 GB under a 1 GB cap where `26.11` OOM'd) ([CHOps 26.12 Deep Dive](https://www.ch-ops.io/blog/clickhouse-2612-release-features-changes-upgrades)).

## 2. Design Trade-Offs & The `SharedMergeTree` FOSS Boundary

- **Closed-Source Compute-Storage Separation (`SharedMergeTree`)**:
  - While ClickHouse core remains Apache-2.0, **`SharedMergeTree`**—ClickHouse Inc.'s stateless, leaderless S3-backed table engine with Keeper-coordinated metadata—is **closed-source and exclusive to ClickHouse Cloud / ClickHouse Private** ([Altinity Analysis](https://altinity.com/blog/is-clickhouse-moving-away-from-open-source), [Jan 2026 Compute-Storage Separation Literature Review](https://github.com/kasimeka/clickhouse-compute-storage-separation-literature-review)).
- **Self-Hosted FOSS S3 Limitations (`ReplicatedMergeTree` vs. `s3_plain_rewritable`)**:
  - Self-hosted OSS clusters have two imperfect native S3 paths:
    1. **`ReplicatedMergeTree` on S3**: Stores data parts in S3/R2, but keeps table metadata on local disks and relies on replica-to-replica replication rather than true stateless autoscaling.
    2. **`s3_plain_rewritable`**: Co-locates data and metadata on S3 with no Keeper needed and supports read-only polling replicas (`25.4+`), **but** is strictly single-writer (no HA/atomic failover without shutting down the writer first; standby writers tracked in `#91613`) and lacks `ALTER TABLE ... DELETE/UPDATE` mutations (tracked in `#91611`) ([Compute-Storage Separation Review](https://github.com/kasimeka/clickhouse-compute-storage-separation-literature-review)).
- **Open-Table Workaround (Iceberg / Vortex on R2)**:
  - Because `25.8`–`26.11` made ClickHouse's native Parquet, Iceberg, and Vortex readers first-class with Parallel Replicas, self-hosted deployments can bypass the `SharedMergeTree` gap for analytical/lakehouse workloads by landing immutable data in **Cloudflare R2 / Garage Iceberg or Vortex tables** and keeping only hot/real-time windows in local NVMe `MergeTree`.
- **Behavioral Breaking Change in `26.12`**:
  - `count(state)` on aggregate-state columns now implicitly merges stored counts instead of counting rows (`implicit_merge_of_aggregate_function_states = 0` restores legacy behavior) ([CHOps 26.12 Deep Dive](https://www.ch-ops.io/blog/clickhouse-2612-release-features-changes-upgrades)).

## 3. Comparison: ClickHouse OSS (`26.12`) vs. DuckDB/DuckLake vs. PostgreSQL (`19`)

| Dimension                             | ClickHouse OSS (`26.12`)                                                                               | DuckDB `2.0` + DuckLake `1.1`                                                     | PostgreSQL (`18`–`19`)                                            |
| :------------------------------------ | :----------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------- | :---------------------------------------------------------------- |
| **License & Governance**              | Apache-2.0 core; `SharedMergeTree` closed-source Cloud-only                                            | MIT (fully open)                                                                  | PostgreSQL License (fully open)                                   |
| **Sweet Spot**                        | High-concurrency real-time OLAP, logs/traces, streaming (`SELECT STREAM`), massive `QBit` vector scans | Embedded / single-node analytics, R2 lakehouse (`DuckLake`), lightweight CLI/Wasm | OLTP, ACID transactions, relational authority, moderate analytics |
| **Object-Storage Compute Separation** | Weak in FOSS (`s3_plain_rewritable` single-writer) unless querying open Iceberg/Vortex                 | Native stateless compute over R2/S3 Parquet + SQL catalog                         | Via Neon Pageserver or external FDW/lakehouse extensions          |
| **Compression & Vectors**             | Adaptive codecs (`Wallaby`, `MinLZ`, `MISA77`) + `QBit` bit-plane & RaBitQ two-stage vectors           | Parquet ZSTD/ALP + `vss` HNSW                                                     | TOAST + `pgvector` / `pgvectorscale`                              |
| **Edge / Wasm / Android**             | Server/cluster C++ daemon (`chDB` in-process Python/C++/Rust); no Wasm/Android                         | Native Rust/C++/Wasm/Android embedded library                                     | Server daemon (PGlite for Wasm)                                   |

## 4. Cross-Platform, Kubernetes (Talos/LINSTOR) & Cloudflare R2 Implications

- **Talos Linux + LINSTOR/DRBD Homelab & `Fleet`**:
  - Self-hosted ClickHouse (`26.12`) with local NVMe or LINSTOR-backed `MergeTree` + `TTL ... RECOMPRESS CODEC(MISA77)` + cold tiering to **Cloudflare R2 / Garage** is an exceptionally dense telemetry, log, and benchmark-history store—especially now that `IN` subqueries and `LIMIT BY` spill cleanly to disk under tight pod memory limits.
- **Interoperability with Cloudflare Pipelines & `DuckLake`**:
  - ClickHouse's Iceberg REST Catalog + native Parquet reader (`25.8+`) and `FORMAT SQLite` export (`26.10`) let `Fleet` and `Atlas` query the exact same **Cloudflare R2 Iceberg** tables written by Cloudflare Pipelines or DuckLake, and even emit compact `.sqlite` snapshots for offline `id` / `Launchpad` clients.

## 5. Concrete Relevance to `Fleet`, `Atlas`, `Super` & `Launchpad`

1. **`Fleet` Observability, Telemetry & Geo Tracking**:
   - ClickHouse `26.6`–`26.12` (`SELECT STREAM`, GeoJSON/MVT tiles, adaptive codecs, profile-event quotas, and `LIMIT BY` disk spill) is a strong self-hosted candidate for `Fleet` telemetry and Homelab/Talos observability—without paying ClickHouse Cloud's `SharedMergeTree` tax if hot data stays on local NVMe/LINSTOR and cold history lands in R2 Iceberg/Vortex.
2. **`Atlas` Hybrid Vector + Analytical Queries**:
   - `QBit` strided bit-plane vectors and `CODEC(Quantized('rabitq', ...))` automatic two-stage rescoring (`26.7`) let `Atlas` tune recall vs. I/O dynamically per query without maintaining a separate HNSW RAM index.
3. **Avoid `SharedMergeTree` Lock-In**:
   - Treat ClickHouse Cloud's `SharedMergeTree` as proprietary vendor lock-in; for self-hosted `developing-today/code` infrastructure, anchor durable analytical storage in **open Iceberg / Vortex on Cloudflare R2 or Garage** so ClickHouse, DuckDB, and Rust/DataFusion engines can all read the same bytes.

## 6. Verification Notes & Source Provenance

- **Verified Facts**: All release dates, feature names, SQL syntax, benchmark figures (`1.8x` native Parquet ClickBench, `70 MiB -> 35.5 MiB` adaptive codecs, `129 MiB -> 2.54 MiB` `IN` spill, `17.6M`-user `LIMIT BY` spill, `Wallaby`/`MinLZ`/`MISA77` characteristics, `QBit` 8-bit ~99–99.5% recall), Apache-2.0 core license, and `SharedMergeTree` closed-source boundary are verified directly from ClickHouse official release blogs, CHOps deep dives, Altinity, and the Jan 2026 compute-storage separation review.
- **Unverified / Open Questions**: Vendor-reported `Wallaby`/`MinLZ`/`MISA77` and `1.8x` Parquet benchmark numbers are ClickHouse/CHOps figures not independently re-benchmarked on the Threadripper/Talos homelab hardware; `s3_plain_rewritable` standby-writer (`#91613`) and mutation (`#91611`) roadmap items remain unverified as shipped in `26.12`.
