# DeepSeek `SmallPond` (2025–2026): Partition-Level Distributed DuckDB over Ray & `3FS`, 110.5 TiB GraySort, Late-2026 Adoption Reality & vs. DuckLake, Daft and Cloudflare R2 for Fleet & Atlas (2026)

- **Category**: Databases, AuthZ & Infra — Distributed Analytics, Embedded OLAP Scale-Out & AI Data Preprocessing
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Primary Targets**: [`deepseek-ai/smallpond`](https://github.com/deepseek-ai/smallpond) (MIT), [Open Source AI Map — `smallpond` Audit (Dec 2026)](https://www.aipotluck.org/product/smallpond), [DuckDB Goes Distributed (`mehdio`)](https://blog.mehdio.com/p/duckdb-goes-distributed-deepseeks), [Understanding `smallpond` & `3FS` (`Definite.app`)](https://www.definite.app/blog/smallpond)
- **Related Catalog Articles**:
  - [DeepSeek `3FS` (Fire-Flyer File System): CRAQ Chain Replication, FoundationDB & `usrbio` vs. DRBD/LINSTOR](./deepseek-3fs-fire-flyer-file-system-2025-2026-craq-chain-replication-foundationdb-stateless-metadata-usrbio-vs-fuse-vnext-erasure-coding-kvcache-and-vs-drbd-linstor-for-fleet-and-homelab-2026.md)
  - [DuckDB 2.0 LTS, Quack Server & DuckLake 1.1 SQL Lakehouse on Cloudflare R2](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md)
  - [DuckLake 1.0 SQL Catalog vs. Apache Iceberg v3](./ducklake-10-sql-catalog-vs-apache-iceberg-v3-2026.md)
  - [Cloudflare Basin SQL & Basin Catalog GA (DataFusion + Iceberg REST)](./cloudflare-basin-sql-and-basin-catalog-ga-late-2026-datafusion-iceberg-rest-compaction-pricing-and-limits-vs-ducklake-lakekeeper-and-bigquery-2026.md)
  - [ClickHouse 25.8–26.12 (Iceberg, Vortex, QBit & SharedMergeTree FOSS Boundary)](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md)
  - [LanceDB & Lance 2.3 Planar Layout & R2/GCS Lakehouse](./lancedb-and-lance-23-2025-2026-planar-layout-bitpacking-lancedb-c-namespace-and-r2-gcs-lakehouse-vs-qdrant-slatedb-and-ducklake-2026.md)
  - [`pg_lake` Apache-2.0 Iceberg & `pg_clickhouse` vs. DuckLake 1.1](./pg-lake-apache2-iceberg-and-pg-clickhouse-010-2025-2026-postgres-lakehouse-and-olap-pushdown-vs-ducklake-11-and-pg-duckdb-on-r2-for-fleet-and-atlas-2026.md)
  - [Apache Paimon 1.0 LSM Streaming Lakehouse vs. Iceberg v3 & DuckLake](./apache-paimon-10-lsm-streaming-lakehouse-vs-iceberg-v3-hudi-10-and-ducklake-2026.md)
- **Program Refs**: `Refs #20785`
- **Last Researched**: 2027-01-01

---

## 1. Executive Summary

Released on **February 28, 2025** during DeepSeek's Open Source Week under a clean **MIT License**, **`SmallPond`** (`deepseek-ai/smallpond`) is a lightweight Python distributed data-processing framework that scales in-process **DuckDB** to petabyte-class Parquet pipelines by pairing **manual partition-level scheduling** (optional Ray Core or built-in scheduler) with DeepSeek's RDMA/NVMe distributed filesystem (**[`3FS`](./deepseek-3fs-fire-flyer-file-system-2025-2026-craq-chain-replication-foundationdb-stateless-metadata-usrbio-vs-fuse-vnext-erasure-coding-kvcache-and-vs-drbd-linstor-for-fleet-and-homelab-2026.md)**) ([GitHub `smallpond`](https://github.com/deepseek-ai/smallpond), [Analytics Vidhya](https://www.analyticsvidhya.com/blog/2025/03/guide-to-smallpond/)).

SmallPond's headline GraySort result—sorting **110.5 TiB** across **8,192 partitions** in **30 minutes 14 seconds (3.66 TiB/min)** on 50 compute nodes and 25 `3FS` storage nodes—proved that stateless DuckDB workers over a fast shared filesystem can rival JVM-heavy Spark clusters without long-running coordinator daemons ([GitHub `smallpond`](https://github.com/deepseek-ai/smallpond)). Yet late-2026 telemetry tells a sobering adoption story: PyPI recorded only **244 trailing-30-day downloads** in August 2026 ([Open Source AI Map](https://www.aipotluck.org/product/smallpond)). Because SmallPond requires manual `repartition()`, Linux-only Python packaging, and `3FS`/RDMA storage to shine—and lags plain single-node DuckDB below ~10 TB—**Fleet**, **Atlas**, and **Launchpad** are better served by **DuckDB 2.0 LTS + DuckLake 1.1 on Cloudflare R2** (or Cloudflare Basin / ClickHouse), borrowing SmallPond's _pattern_ (stateless partition-scoped DuckDB batch jobs over shared storage) rather than adopting the library directly.

---

## 2. Architecture & Execution Model

### 2.1 Lazy Logical DAG & Partition-Level DuckDB Isolation

SmallPond exposes a minimal Python DataFrame API (`read_parquet`, `repartition`, `map`, `filter`, `partial_sql`) backed by a lazy DAG of logical nodes (`DataSourceNode`, `HashPartitionNode`, `SqlEngineNode`) that only executes when an explicit action (`write_parquet()`, `to_pandas()`, `compute()`, `count()`, `take()`) is called ([`mehdio`](https://blog.mehdio.com/p/duckdb-goes-distributed-deepseeks)).

Its defining architectural choice is **coarse-grained partition-level distribution**:

- **How SmallPond Scales**: Each partition is handed in its entirety to an isolated **in-process DuckDB instance** (which still parallelizes internally across local CPU threads).
- **How Spark / Daft / DataFusion Scale**: Operator-level query plans split individual joins, aggregations, and shuffles into fine-grained distributed stages with cost-based optimizers ([Orange Business](https://medium.com/orange-business/distributed-duckdb-with-smallpond-a-single-node-scenario-acaf6b6039bf)).
- **Manual Repartitioning Gate**: Before executing `partial_sql`, the high-level API requires explicit `repartition(npartitions, ...)` using one of four strategies: file count, `by_rows`, `hash_by` (column hash), or column `by` ([Orange Business](https://medium.com/orange-business/distributed-duckdb-with-smallpond-a-single-node-scenario-acaf6b6039bf), [Analytics Vidhya](https://www.analyticsvidhya.com/blog/2025/03/guide-to-smallpond/)).

### 2.2 Optional Ray Core & The `3FS` Shared-Storage Premise

- **Scheduler Decoupling**: SmallPond originally shipped with its own lightweight scheduler; **Ray Core** was integrated later for cluster flexibility, so SmallPond does not strictly depend on Ray ([Orange Business](https://medium.com/orange-business/distributed-duckdb-with-smallpond-a-single-node-scenario-acaf6b6039bf)).
- **Why No Long-Running Services Work**: Avoiding Spark's shuffle service and master/worker daemons only works because **`3FS`** provides a high-throughput, strongly consistent, RDMA-backed shared POSIX namespace where Parquet partitions and shuffle files live directly on NVMe storage nodes ([GitHub `smallpond`](https://github.com/deepseek-ai/smallpond), [`3FS` catalog article](./deepseek-3fs-fire-flyer-file-system-2025-2026-craq-chain-replication-foundationdb-stateless-metadata-usrbio-vs-fuse-vnext-erasure-coding-kvcache-and-vs-drbd-linstor-for-fleet-and-homelab-2026.md)). Without `3FS`-class shared storage, SmallPond's partition-file handoffs bottleneck on network/object-store latency.

---

## 3. Benchmarks, 2026 Adoption Reality & Comparison Matrix

### 3.1 GraySort Benchmark vs. Scale Thresholds

- **Vendor Benchmark (GraySort)**: 50 compute nodes + 25 `3FS` storage nodes sorted **110.5 TiB** across **8,192 partitions** in **30m 14s** (**3.66 TiB/min**) ([GitHub `smallpond`](https://github.com/deepseek-ai/smallpond), [Analytics Vidhya](https://www.analyticsvidhya.com/blog/2025/03/guide-to-smallpond/)).
- **Scale Thresholds (Community Engineering Consensus)**:
  - **< 10 TB**: Plain single-node DuckDB (or DuckLake on R2/S3) is faster and far simpler; SmallPond without `3FS` adds scheduling and repartitioning overhead ([Definite.app](https://www.definite.app/blog/smallpond)).
  - **10 TB – 1 PB+**: SmallPond shines on embarrassingly parallel Parquet preprocessing, log crunching, and AI corpus sorting—_provided_ a dedicated RDMA/`3FS` cluster and DevOps team already exist ([Definite.app](https://www.definite.app/blog/smallpond)).
- **Late-2026 Adoption Audit**: Verified MIT license with zero open-core/enterprise gating (Dec 11, 2026), but trailing-30-day PyPI downloads stood at just **244** as of August 13, 2026—reflecting its niche fit as an internal DeepSeek AI-cluster utility rather than a general-purpose lakehouse engine ([Open Source AI Map](https://www.aipotluck.org/product/smallpond)).

### 3.2 Comparative Architecture Matrix

| Dimension                 | DeepSeek `SmallPond` (MIT)                             | DuckDB 2.0 LTS + DuckLake 1.1             | Daft (Ray / Native)                          | Cloudflare Basin SQL (DataFusion)   |
| :------------------------ | :----------------------------------------------------- | :---------------------------------------- | :------------------------------------------- | :---------------------------------- |
| **Execution Granularity** | Coarse partition-level (1 DuckDB per partition)        | Single-node vectorized OLAP (async I/O)   | Fine-grained operator-level DAG              | Managed distributed DataFusion      |
| **Partitioning & Joins**  | **Manual `repartition()`**; weak cross-partition joins | Automatic single-node CBO + spill-to-disk | Automatic distributed shuffles & multi-modal | Automatic Iceberg partition pruning |
| **Storage Assumption**    | Shared RDMA/NVMe POSIX (`3FS`)                         | Object storage (R2/S3/GCS) + SQL catalog  | Object storage (S3/R2/GCS) + Arrow           | Cloudflare R2 + Iceberg REST        |
| **OS / Platform Reach**   | **Linux-only** Python (`3.8–3.12`)                     | Linux/macOS/Windows/Wasm/Android          | Linux/macOS/Windows                          | Serverless edge / HTTP API          |
| **Sweet Spot**            | 10 TB–PB+ AI corpus sort/ETL on `3FS`                  | < 10 TB Fleet/Atlas/Launchpad lakehouse   | Multi-modal Python/AI ETL on Ray             | Zero-ops streaming Iceberg on R2    |

_Sources_: [GitHub `smallpond`](https://github.com/deepseek-ai/smallpond), [Orange Business](https://medium.com/orange-business/distributed-duckdb-with-smallpond-a-single-node-scenario-acaf6b6039bf), [Definite.app](https://www.definite.app/blog/smallpond), [DuckDB 2.0 / DuckLake 1.1 article](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md), [Cloudflare Basin SQL article](./cloudflare-basin-sql-and-basin-catalog-ga-late-2026-datafusion-iceberg-rest-compaction-pricing-and-limits-vs-ducklake-lakekeeper-and-bigquery-2026.md).

---

## 4. Design Trade-Offs & Failure Modes

1. **Manual Partition Skew & OOM**: Because SmallPond delegates partition sizing to the developer, skewed `hash_by` keys or underspecified `npartitions` can blow past a worker's RAM inside an individual DuckDB instance.
2. **Poor Complex Join Ergonomics**: Without a distributed cost-based optimizer, multi-way joins across unaligned partitions require hand-crafted `repartition(hash_by=...)` stages—making ad-hoc BI/SQL queries brittle compared to ClickHouse, DataFusion, or Spark ([Definite.app](https://www.definite.app/blog/smallpond), [`mehdio`](https://blog.mehdio.com/p/duckdb-goes-distributed-deepseeks)).
3. **Ecosystem & Platform Lock**: Linux-only `pip` wheels, Python `3.8–3.12` constraints, and minimal external adoption (244 monthly PyPI downloads in Aug 2026) create real maintenance and dependency-rot risk for production stacks outside DeepSeek's cluster ([Analytics Vidhya](https://www.analyticsvidhya.com/blog/2025/03/guide-to-smallpond/), [Open Source AI Map](https://www.aipotluck.org/product/smallpond)).

---

## 5. Cross-Platform, Wasm & Android Implications

SmallPond itself has **zero Wasm, macOS, Windows, or Android client viability** (Linux Python + Ray + `3FS`). However, its underlying **Parquet + DuckDB SQL** contract is 100% portable: datasets produced by server-side partitioned DuckDB batch jobs can be queried directly in-browser via DuckDB-Wasm or on Android/desktop via embedded DuckDB/Arrow without schema translation.

---

## 6. Concrete Relevance to Our Projects (Fleet, Atlas, Launchpad, Homelab)

- **Do Not Deploy SmallPond + `3FS` for Fleet/Homelab**: Our workloads sit well under SmallPond's 10 TB–1 PB RDMA threshold and run on Talos Linux / Cloudflare R2 / GCP rather than 75-node RDMA `3FS` clusters. Use **DuckDB 2.0 LTS + DuckLake 1.1 on R2** (or **Cloudflare Basin SQL**) for Fleet/Atlas analytics.
- **Steal the Architectural Pattern (Stateless Partitioned DuckDB Jobs)**: When Fleet or Atlas _does_ need to preprocess multi-terabyte Parquet corpora (e.g., code-graph indexing or benchmark logs), replicate SmallPond's core trick natively as **Kubernetes Indexed Jobs** (one stateless DuckDB container per `hash_by` Parquet partition reading/writing R2/GCS)—zero Ray cluster, zero `3FS`, zero Linux-Python lock-in.

---

## 7. Fact / Claim / Speculation Separation

- **Verified Facts**: Release date (Feb 28, 2025), MIT license with no enterprise paywalls (verified Dec 11, 2026), lazy DAG + manual `repartition()` + partition-level DuckDB execution + optional Ray Core, Linux-only Python `3.8–3.12` support, and Aug 13, 2026 trailing-30-day PyPI downloads of 244 ([GitHub `smallpond`](https://github.com/deepseek-ai/smallpond), [Open Source AI Map](https://www.aipotluck.org/product/smallpond), [Orange Business](https://medium.com/orange-business/distributed-duckdb-with-smallpond-a-single-node-scenario-acaf6b6039bf)).
- **Vendor Benchmarks**: GraySort 110.5 TiB across 8,192 partitions in 30m 14s (3.66 TiB/min) on 50 compute + 25 `3FS` nodes ([GitHub `smallpond`](https://github.com/deepseek-ai/smallpond)).
- **Architectural Recommendation**: Rejecting direct SmallPond/`3FS` adoption for Fleet/Atlas in favor of DuckDB 2.0 + DuckLake 1.1 on R2 and K8s Indexed-Job partitioned DuckDB workers.

---

## 8. Primary Citations & Links

1. [`deepseek-ai/smallpond` — GitHub Repository & GraySort Benchmark](https://github.com/deepseek-ai/smallpond)
2. [Open Source AI Map — `smallpond` License & PyPI Adoption Audit (Aug–Dec 2026)](https://www.aipotluck.org/product/smallpond)
3. [`mehdio` — DuckDB Goes Distributed? DeepSeek's `smallpond` Takes on Big Data (Feb 28, 2025)](https://blog.mehdio.com/p/duckdb-goes-distributed-deepseeks)
4. [Orange Business — Distributed DuckDB with Smallpond: Architecture & Ray Decoupling (Apr 2025)](https://medium.com/orange-business/distributed-duckdb-with-smallpond-a-single-node-scenario-acaf6b6039bf)
5. [Definite.app — Understanding `smallpond` and `3FS`: Scale Thresholds & Trade-Offs (Mar 2025)](https://www.definite.app/blog/smallpond)
6. [Analytics Vidhya — Comprehensive Guide to DeepSeek Smallpond (Mar 2025)](https://www.analyticsvidhya.com/blog/2025/03/guide-to-smallpond/)
