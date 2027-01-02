# StarRocks v3.5 to v4.2.1 (2025–2026): Shared-Data MPP Lakehouse, Range Auto-Splitting, Iceberg `MERGE INTO`, Vectorscan/CVE Hardening, and Cloudflare R2 Fit for `fleet` and `atlas`

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Tracking**: `Refs #20785`
- **Last Verified**: 2027-01-02
- **Primary Sources**:
  - [StarRocks Releases (GitHub)](https://github.com/StarRocks/starrocks/releases)
  - [StarRocks 4.2.1 Release Notes (NewReleases)](https://newreleases.io/project/github/StarRocks/starrocks/release/4.2.1)
  - [StarRocks Version 4.2 Release Notes](https://docs.starrocks.io/docs/release_notes/release-4.2/)
  - [StarRocks 4.1: Built for Production, Designed to Simplify](https://www.starrocks.io/blog/starrocks-4.1-now-available-built-for-production-designed-to-simplify.html)
  - [StarRocks Version 4.0 Release Notes](https://docs.starrocks.io/docs/4.0/release_notes/release-4.0/)
  - [StarRocks 4.0 Now Available](https://www.starrocks.io/blog/starrocks-4.0-now-available.html)
  - [Introducing StarRocks 3.5](https://www.starrocks.io/blog/introducing-starrocks-3-5/index.html)
  - [StarRocks `CREATE STORAGE VOLUME` Reference](https://docs.starrocks.io/docs/sql-reference/sql-statements/cluster-management/storage_volume/CREATE_STORAGE_VOLUME/)
  - [StarRocks Iceberg External Catalog Docs](https://docs.starrocks.io/docs/data_source/catalog/iceberg/)
  - [StarRocks Disaster Recovery on Kubernetes (`kube-starrocks`)](https://www.starrocks.io/blog/starrocks-disaster-recovery-on-kubernetes-a-practical-guide-to-cluster-snapshot/index.html)
  - [ClickHouse vs StarRocks vs Doris (2026) — XERJ](https://xerj.org/compare/clickhouse-vs-starrocks-vs-doris-2026)
  - [ClickHouse vs StarRocks Performance Comparison — OneUptime](https://oneuptime.com/blog/post/2026-03-31-clickhouse-vs-starrocks-performance/view)
  - [The OLAP Benchmark Wars Are Lying to You — Medium (Sep 2026)](https://medium.com/@kabirbakovic/the-olap-benchmark-wars-are-lying-to-you-what-clickhouse-vs-7a745bd4d405)

## Executive Summary

**StarRocks** ([StarRocks/starrocks](https://github.com/StarRocks/starrocks/releases), **12,378 GitHub stars** as of Dec 26, 2026, compared against ClickHouse at 51,781 stars and Apache Doris at 16,357 stars) shipped **`v4.2.1`** on **December 16, 2026**. Originating as a fork of Apache Doris with a full cost-based optimizer (CBO) and vectorized C++ MPP execution engine, StarRocks evolved across **`v3.5` → `v4.0` → `v4.1` → `v4.2.1`** from a shared-nothing real-time OLAP database into a **shared-data lakehouse and analytical engine** capable of running stateless Compute Nodes (CNs) over S3-compatible object storage (including **Cloudflare R2** and **Cloudflare R2 Data Catalog**) with local NVMe data caching.

For `developing-today/code`, StarRocks occupies a distinct niche relative to **ClickHouse**, **DuckDB/DuckLake**, and **Cloudflare Basin**:

- Where ClickHouse excels at single-table append-heavy event logs/telemetry and ultra-high columnar compression, StarRocks targets **multi-table star-schema joins, real-time Primary-Key upserts, and direct Apache Iceberg read/write acceleration** without forcing teams to denormalize every dimension table.
- In **`v4.1`–`v4.2.1`**, StarRocks directly attacked its historic operational pain points—manual bucket tuning, small-tablet metadata bloat, slow partition-level materialized view refreshes, and shared-data commit/publish hazards—by making **range-based auto-splitting** the default in shared-data clusters, introducing **100 GB large-capacity tablets**, **version-range delta MV refresh**, **shared-data vector indexes**, and **Iceberg `MERGE INTO`**.

## Architecture & Evolution (`v3.5` → `v4.2.1`)

StarRocks uses a **Frontend (FE)** / **Backend (BE)** or **Compute Node (CN)** split over the MySQL wire protocol:

- **FEs (Java)**: Handle SQL parsing, the cost-based optimizer (CBO), metadata management, and transaction coordination. Starting in **`v4.2`**, FEs recommend **JDK 21** (JDK 17 is deprecated with startup warnings, and `JAVA_OPTS_FOR_JDK_*` variables are removed in favor of `JAVA_OPTS`).
- **BEs / CNs (C++)**: Execute vectorized SIMD query fragments. In **shared-nothing** mode, BEs own local disk replicas; in **shared-data** mode (`enabledBe: false, enabledCn: true` in Kubernetes), **StarMgr** and **Starlet** decouple persistent storage onto S3-compatible object storage (`CREATE STORAGE VOLUME ... TYPE = S3`) while CNs maintain local NVMe caches.

### Release Timeline & Verified Milestones

| Release               | Date         | Key Verified Capabilities & Operational Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| :-------------------- | :----------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v3.5`**            | Aug 2025     | Shared-data **Cluster Snapshots** (zero-copy object-storage DR), **Load Spill**, time-based partition merge & automated TTL (`partition_retention_condition`), multi-column partitioned MVs, multi-statement transactions (Beta), automatic global dictionaries for external Parquet/ORC, S3 path-style access (`aws.s3.enable_path_style_access`), LDAP group RBAC, MySQL SSL.                                                                                                                                                                                                                        |
| **`v4.0`**            | Oct 2025     | Optimized hash/merge joins & partition-wise spillable aggregations, **Flat JSON V2** (zone maps, global dicts, late materialization), **Decimal256**, **ASOF JOIN**, GA multi-statement `BEGIN`/`COMMIT`/`ROLLBACK`, **SQL Plan Manager (Preview)**, Iceberg hidden partition writes + sort keys + spillable writes, smarter compaction, catalog-centric access control. `4.0.x` maintenance added `StarMgr`/`Starlet v4.0.10`, `jemalloc` oversize arena + ARM64 4K-page build, `enable_poco_client_for_aws_sdk = false`, and ZooKeeper 3.9.6 (`CVE-2026-59739`, `CVE-2026-59969`, `CVE-2026-79993`). |
| **`v4.1`**            | Apr 2026     | **Multi-tenant range-based tablet auto-splitting** (metadata-layer dynamic distribution from sort keys), **large-capacity tablets (100 GB target)**, **Fast Schema Evolution V2**, native vectorized **Variant** type, **version-range delta incremental MV refresh**.                                                                                                                                                                                                                                                                                                                                 |
| **`v4.2` / `v4.2.1`** | Dec 16, 2026 | **Default range distribution in shared-data clusters**, **shared-data vector indexes**, **AI functions**, **native GEO types**, **Iceberg `MERGE INTO`**, default **file bundling** for new async MVs (`enable_file_bundling`), **GIN indexes GA**, `remote_io_scheduler_enable` default change, `lake_batch_publish_min_version_num` deprecated/ignored, experimental flexible partial updates, **Rocky Linux 9 (`glibc >= 2.34`)** replacing CentOS 7, and December 2026 security floor.                                                                                                             |

## Security Floor & Failure Modes (`v4.2.1`, Dec 2026)

### December 2026 CVE & Engine Hardening (`v4.2.1`)

- **Vectorscan 5.4.14 migration**: Replaced the patched Hyperscan `5.4.0` on `x86_64` across all architectures, fixing an **AVX-512 matching bug, a stack buffer overflow, and out-of-bounds reads** (`#79658`).
- **Dependency CVE bumps**:
  - `CVE-2026-102554`, `CVE-2026-93451`, `CVE-2026-108106`: Guava `33.7.2-jre` and `snappy-java 1.1.10.9` (`#81859`).
  - `CVE-2026-124851`: `zstd 1.6.0` and `zstd-jni 1.6.0-1` (`#84437`, `#84438`).
  - `CVE-2026-97054`: `pprof` bumped to `release/20261120` and rebuilt with Go `1.26.11` (`#84059`).
- **Silent data-loss & crash fixes**: Fixed a bug where the HTTP result writer (used by HTTP JSON sinks and internal FE queries) **silently dropped rows when a batch exceeded 1 GiB** (`#86111`), and fixed a BE crash when `assert_true` received a `NULL` message chunk.

### Operational Failure Modes & Upgrade/Downgrade Traps

1. **Strict Downgrade Floors**:
   - Clusters upgraded to `v4.0` **must not** downgrade to `v3.5.0` or `v3.5.1` (causes metadata incompatibility and FE crash; minimum target is `v3.5.2`).
   - Clusters upgraded to `v4.2` **cannot** downgrade earlier than **`v4.1.9`**.
   - Enabling `enable_binary_plain_delta_offset = true` (default `false`) writes segment encodings unreadable by versions earlier than `v4.2`.
2. **Shared-Data Commit/Publish Hazards (Hardened in `v4.0`–`v4.2`)**:
   - Prior shared-data deployments could commit transactions with incomplete combined transaction logs—failing publish indefinitely—or stall in `COMMITTED` state when `lake_batch_publish_min_version_num > 1`. `v4.0` refuses incomplete txn logs at commit (`replication_num` no longer weakens shared-data write quorum), and `v4.2` deprecates/ignores `lake_batch_publish_min_version_num`.
3. **Iceberg Metrics Change (`v4.2`)**:
   - Data files written to Iceberg now obey `write.metadata.metrics.*`, defaulting to `truncate(16)` instead of full column statistics unless `write.metadata.metrics.default = 'full'` is set explicitly—which can alter partition/file pruning behavior on wide string columns.
4. **OS & Runtime Floor (`v4.2`)**:
   - CentOS 7 binaries are discontinued; Rocky Linux 9 artifacts require **`glibc >= 2.34`** (incompatible with EL7/EL8 and Amazon Linux 2).
5. **Kubernetes DR Cleanup Requirement**:
   - When restoring a `StarRocksCluster` via `kube-starrocks` (`v1.10.0+`) from an object-storage cluster snapshot (`ADMIN SET AUTOMATED CLUSTER SNAPSHOT`), restoring into an _existing_ cluster requires scaling FE and CN StatefulSets to `0` and deleting both FE metadata PVCs and CN cache PVCs first.

## Benchmarks: Verified Claims vs. Benchmark Caveats

Independent 2026 analyses ([XERJ](https://xerj.org/compare/clickhouse-vs-starrocks-vs-doris-2026), [OneUptime](https://oneuptime.com/blog/post/2026-03-31-clickhouse-vs-starrocks-performance/view), [OLAP Benchmark Wars](https://medium.com/@kabirbakovic/the-olap-benchmark-wars-are-lying-to-you-what-clickhouse-vs-7a745bd4d405)) stress that vendor benchmarks optimize for each engine's home turf:

- **Single-table scans & compression**: ClickHouse typically maintains a slight edge in raw columnar compression and denormalized single-table scans; on Star Schema Benchmark (SSB) single-table queries, both engines often land within ~20% of each other (50–200 ms class).
- **Multi-table joins & real-time upserts**: StarRocks' CBO + MPP runtime adaptive joins consistently beat ClickHouse on normalized multi-table star-schema joins and immediate-consistency Primary-Key upserts.
- **Vendor-reported StarRocks `4.0`–`4.1` gains** (treat as vendor claims until reproduced on target workloads):
  - `v4.0` smarter compaction: **70%–90% reduction in cloud object-storage API calls** vs. `v3.3`.
  - `v4.1` range-based auto-splitting (200 GB, 32 concurrent threads): **1.86× throughput** and **P99 latency drop from 36.6 s to 11.5 s** vs. static hash distribution.
  - `v4.1` version-range delta MV refresh (100 GB benchmark): **7–30× faster** than partition-based refresh.

## Practical Fit for `developing-today/code` (`fleet`, `atlas`, Talos K8s & Cloudflare R2)

1. **Cloudflare R2 & R2 Data Catalog Integration**:
   - StarRocks shared-data `CREATE STORAGE VOLUME` supports S3-compatible endpoints with `aws.s3.enable_path_style_access = true` and `aws.s3.enable_partitioned_prefix = true` (default 256 prefixes, valid range `4..1024`; note that partitioned prefix requires a bucket-root `LOCATIONS` path without a subpath).
   - StarRocks' Iceberg catalog natively documents **Cloudflare R2 Data Catalog** as an external metastore—making StarRocks a viable self-hosted Talos Kubernetes query/acceleration tier over R2-hosted Iceberg tables alongside **Lakekeeper** or **Cloudflare Basin**.
2. **Talos Linux & Homelab Footprint Trade-Off**:
   - Because StarRocks FEs run on the JVM (JDK 21 recommended) and CNs are heavy C++ analytical workers, StarRocks is **overkill for small `id` or `launchpad` edge workloads** where DuckDB/DuckLake or Cloudflare D1/Basin suffice.
   - Its sweet spot for `fleet` and `atlas` is a **dedicated multi-tenant analytical or lakehouse-federation tier on Talos Kubernetes** (`starrocks-kubernetes-operator`, shared-data CN mode with NVMe local cache + R2 storage volume) when normalized multi-table joins, real-time Primary-Key upserts, or Iceberg `MERGE INTO` are required and ClickHouse's proprietary `SharedMergeTree` boundary is undesirable.
3. **ARM64 Node Readiness**:
   - `v4.0.x` ships a dedicated **4K-page `jemalloc` build alongside the 64K-page build on ARM64**, preventing the 64K-page memory overhead trap on standard 4K-page Linux/Talos ARM64 kernels.

## Related Catalog Entries

- [ClickHouse 25.8 to 26.12 (2025–2026): Iceberg, Vortex, QBit Vectors, Adaptive Codecs, and SharedMergeTree FOSS Boundary](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md)
- [Cloudflare R2 (2025–2027): Pricing Shift, 100 Gbps Bandwidth, Local Uploads, Data Catalog Billing, and Nix Cache Economics](./cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md)
- [Cloudflare Basin SQL and Basin Catalog GA (Late 2026): DataFusion, Iceberg REST Compaction, Pricing, and Limits vs. DuckLake, Lakekeeper, and BigQuery](./cloudflare-basin-sql-and-basin-catalog-ga-late-2026-datafusion-iceberg-rest-compaction-pricing-and-limits-vs-ducklake-lakekeeper-and-bigquery-2026.md)
- [Lakekeeper 0.15.3 (Rust/OpenFGA) and Apache Polaris 1.9.1 (2025–2026): Iceberg REST Catalogs, Credential Vending, and R2/GCS vs. DuckLake](./lakekeeper-0153-rust-openfga-and-apache-polaris-191-2025-2026-iceberg-rest-catalogs-credential-vending-remote-signing-and-r2-gcs-vs-ducklake-for-fleet-and-atlas-2026.md)
- [DuckDB 2.0 LTS, Quack Server, Async I/O, and DuckLake 1.1 SQL Lakehouse on Cloudflare R2](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md)
- [Apache Paimon 1.0: LSM Streaming Lakehouse vs. Iceberg v3, Hudi 1.0, and DuckLake](./apache-paimon-10-lsm-streaming-lakehouse-vs-iceberg-v3-hudi-10-and-ducklake-2026.md)
