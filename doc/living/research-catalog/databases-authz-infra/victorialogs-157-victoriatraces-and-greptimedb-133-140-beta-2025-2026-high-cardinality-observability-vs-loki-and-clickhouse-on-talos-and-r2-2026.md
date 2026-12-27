# `VictoriaLogs v1.57.0`, `VictoriaTraces` & `GreptimeDB v1.3.3`–`1.4.0-beta.2` (2025–2026): High-Cardinality Observability vs. Loki and ClickHouse on Talos Linux & Cloudflare R2

- **Status**: Living Research Entry (Producer-complete, statically audited)
- **Category**: Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Last Verified**: 2026-12-26
- **Related Issue**: `Refs #20785`
- **Companion Entries**:
  - [ClickHouse 25.8–26.12 Iceberg, Vortex, QBit Vectors & SharedMergeTree FOSS Boundary](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md)
  - [DuckDB 2.0 LTS, Quack Server & DuckLake 1.1 on Cloudflare R2](./duckdb-20-lts-quack-server-async-io-and-ducklake-11-sql-lakehouse-on-cloudflare-r2-for-fleet-launchpad-and-id-2026.md)
  - [SlateDB 0.12–0.18.1 Object-Storage LSM Tree & R2 Economics](./slatedb-012-to-0181-2026-object-storage-lsm-tree-writer-fencing-distributed-compaction-mirror-and-r2-economics-for-fleet-and-id-2026.md)
  - [Talos Linux 1.15 Hypervisor, TPM Lock & Sidero Omni 1.15](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
  - [Velero 1.18–1.19.0 Block Data Mover & VolSync on Talos with LINSTOR DR](./velero-118-to-1190-block-data-mover-and-volsync-2025-2026-cncf-sandbox-csi-snapshots-post-minio-s3-worm-and-linstor-dr-on-talos-2026.md)
  - [Garage v2.6 vs. RustFS, VersityGW & Cloudflare R2 for Homelab and Fleet](./garage-v26-vs-rustfs-versitygw-and-cloudflare-r2-for-homelab-and-fleet-object-storage-2026.md)
  - [RisingWave v2.8–v3.2-rc1 Rust Streaming SQL & Hummock Object-Store LSM](./risingwave-v28-to-v32-rc1-2025-2026-rust-streaming-sql-hummock-object-store-lsm-datafusion-iceberg-v3-open-core-boundary-and-vs-materialize-feldera-for-fleet-atlas-and-launchpad-2026.md)

## Executive Summary

Observability storage for Kubernetes (`Talos Linux`) and edge fleets (`fleet`, Threadripper homelab) split in 2025–2026 into two clear architectural camps: **local-block columnar/LSM single-binary engines** (`VictoriaMetrics` + **`VictoriaLogs v1.57.0`** + **`VictoriaTraces`**) versus **object-storage-native unified Rust engines** (**`GreptimeDB v1.3.3` / `v1.4.0-beta.2`**) and SQL/columnar heavyweights (`ClickHouse`, `Loki`):

1. **`VictoriaLogs v1.57.0` (Dec 25, 2026) Crushes Loki on RAM, Disk & Ad-Hoc Search**: Both independent production tests (TrueFoundry's 500 GB / 7-day benchmark: **94% lower query latency**, **~40% less disk**, **3× faster ingest**, **72% less CPU**, **87% less RAM**, [TrueFoundry, Jul 7, 2025](https://www.truefoundry.com/blog/victorialogs-vs-loki)) and vendor benchmarks (14× less RAM than Loki at 40k lines/s; Loki OOM-killing at 15,000 streams / 60k lines/s while VictoriaLogs adds only `+0.2 GiB`, [VictoriaMetrics Blog, Oct 29, 2026](https://victoriametrics.com/blog/structured-log-ingestion-benchmark/)) establish VictoriaLogs as the lowest-overhead log store for single-node and modest Talos clusters.
2. **`VictoriaTraces` Completes the Single-Binary Three-Pillar Stack**: Built on VictoriaLogs' `logstorage` engine with OTLP JSON/protobuf ingest, Jaeger service dependency graphs, `snappy`/`zstd` `maxDataSize` decompression-bomb guards, and a `musl` -> `glibc` cross-compiler fix in `v0.3.0` that lifted a 40-core ingest ceiling by **>4×** on high-core servers ([VictoriaTraces Changelog](https://docs.victoriametrics.com/victoriatraces/changelog/changelog_2025/)).
3. **`GreptimeDB v1.3.3` / `v1.4.0-beta.2` (Dec 18–21, 2026) Targets Unified Rust Object-Store Observability—With Rapid-Churn Durability Caveats**: Written in Rust for S3/R2/GCS object storage with SQL + PromQL (`experimental_narthex=true` cutting 7-day dashboard p50 from `92.6 ms` to `58.3 ms` and CPU by `31%`), parallel `export-v2` (7.25B rows / 64 GiB in `84 s` vs. `1,539 s`), and built-in Rust log `Pipeline` preprocessing, `GreptimeDB` fits long-retention object-store analytics—but its December 2026 release notes also document critical fixed write-loss and GC race bugs (`#11428`, `#11307`, `#11425`, `#11350`) that argue for keeping `VictoriaMetrics`/`VictoriaLogs` as the primary operational alerting plane ([GitHub `GreptimeTeam/greptimedb` Releases](https://github.com/GreptimeTeam/greptimedb/releases)).

## Architecture & Benchmark Comparison (Late 2026)

| Engine | Language & Storage Model | Latest Verified Release (Dec 2026) | Ingest & RAM Profile | Disk & Query Behavior | Primary Failure Mode / Trade-Off |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`VictoriaLogs`** (+ `VictoriaMetrics` / `VictoriaTraces`) | Go; columnar + LSM on local/block NVMe (no S3 requirement) | **`v1.57.0`** & **`v1.52.5` LTS** (Dec 25, 2026, [GitHub](https://github.com/VictoriaMetrics/VictoriaLogs/releases)) | 120k lines/s; **14× less RAM** than Loki at 40k lines/s; `+0.2 GiB` for 3× streams (vendor bench) | Smallest disk (1.8× smaller than Loki, ~5× smaller than ES); per-token index speeds ad-hoc search by 70–94% | Local/block storage oriented (needs PVC/LINSTOR or backup to R2); LogsQL rather than SQL |
| **`Grafana Loki`** | Go; label-indexed chunks on S3/R2 object storage | Production mature | 139k lines/s (protobuf) / 99k (JSON); **OOM-kills at 15k streams / 60k lines/s** (vendor bench) | 1.8× more disk than VictoriaLogs (plain-text line compression); slow brute-force scans on broad labels | High-cardinality label explosion and slow ad-hoc regex/substring searches |
| **`GreptimeDB`** | Rust; decoupled compute + S3/R2/GCS object storage + Arrow/DataFusion | **`v1.3.3`** (Dec 18, 2026) & **`v1.4.0-beta.2`** (Dec 21, 2026, [GitHub](https://github.com/GreptimeTeam/greptimedb/releases)) | Unified metrics + logs + traces; `narthex` PromQL pushes partial agg to datanodes (-31% CPU) | Structured log dictionary/prefix compression (-33% Nginx logs); object-store full-text index | Higher operational complexity (`Metasrv` + datanodes) and active durability/GC bug churn in `1.3`/`1.4-beta` |
| **`ClickStack` / `ClickHouse`** | C++; MergeTree columnar tables | ClickHouse `26.12` | 46k lines/s (ClickStack), 1.3–2.2 GiB RAM (10k–40k lines/s, vendor bench) | 82 MiB / 1M lines (1.5× VictoriaLogs); strong arbitrary SQL analytics | Heavier ingest CPU and ops overhead than single-binary VictoriaLogs |

*Attribution note*: The 120k/139k lines/s, 14× RAM, and 15k-stream Loki OOM figures come from [VictoriaMetrics' October 29, 2026 structured-log benchmark](https://victoriametrics.com/blog/structured-log-ingestion-benchmark/) (vendor-authored); the 94% latency reduction, ~40% disk savings, 72% CPU savings, and 87% RAM savings come from [TrueFoundry's independent 500 GB / 7-day comparison](https://www.truefoundry.com/blog/victorialogs-vs-loki).

## Deep Dive 1: `VictoriaLogs v1.57.0` & `VictoriaTraces` Hardening (Late 2026)

Recent 2026 releases of `VictoriaLogs` ([Changelog](https://docs.victoriametrics.com/victorialogs/changelog/)) and `VictoriaTraces` ([Changelog](https://docs.victoriametrics.com/victoriatraces/changelog/changelog_2025/)) highlight production-hardening patterns worth noting before deploying on Talos Linux:

- **SSRF Defense on Internal & Delete Endpoints (Oct 1, 2026)**: `/internal/force_merge`, `/internal/force_flush`, `/internal/log_new_streams`, `/internal/partition/*`, and `/delete/run_task` now **strictly require HTTP `POST`** to block GET-based SSRF log-deletion and compaction abuse (`#1635`).
- **Cluster RPC Path Split (`v1.56.0` -> `v1.57.0`, Dec 25, 2026)**: `vlinsert` and `vlselect` moved cluster-internal calls to `/internal/rpc/*` (`#2045`). Rolling cluster upgrades MUST upgrade `vlstorage` to `>= v1.56.0` before upgrading `vlinsert`/`vlselect` to `v1.57.0`.
- **Backpressure & Collector Observability**: `v1.56+` exposes `vl_insert_remote_concurrency_limit_reached_total` and `vl_insert_remote_send_queue_full_total` (`#1512`), cuts Kubernetes/File collector idle-file read latency from ~10s to <=2s (`#1872`), and supports Unix domain sockets (`-httpListenAddr=unix:/path/to/socket`, `#1618`).
- **`musl` vs. `glibc` High-Core Scaling Lesson**: `VictoriaTraces v0.3.0` documented that `musl` builds hit a 40-core lock contention ceiling during log/trace ingestion on AMD64/ARM64; switching to `glibc` cross-compilation unlocked **>4×** higher ingestion throughput on many-core Threadripper/EPYC servers (`#517`).

## Deep Dive 2: `GreptimeDB v1.3.3`–`1.4.0-beta.2` (Rust + S3/R2 Unified Storage)

`GreptimeDB` ([Engineering Blog](https://greptime.com/blogs/2025-07-03-unified-observability-storage-rust-greptimedb); [GitHub Releases](https://github.com/GreptimeTeam/greptimedb/releases)) aims to collapse Prometheus, Loki, and Tempo into one Rust engine backed by object storage (S3 / Cloudflare R2 / GCS):

- **Strengths**: Native Rust `Pipeline` preprocessing replaces standalone Fluent Bit/Vector transforms; streaming pre-aggregation (histograms + HyperLogLog UV sketches) cuts dashboard compute by >60%–90%; `v1.4.0-beta.2` `narthex` PromQL engine pushes partial aggregations (`sum by (job) (rate(...))`) to datanodes, cutting 7-day panel p50 latency from `92.6 ms` to `58.3 ms` (`-31%` CPU).
- **2026 Durability & Correctness Audit**: `v1.4.0-beta.2` (Dec 21, 2026) resolved several severe bugs—Arrow Flight bulk writes reporting false success when a slow client lagged (`#11428`), `skip_wal` logical tables failing all reads/writes after crash (`#11307`, with no repair for pre-existing tables), shutdown dropping acknowledged queued rows under `PENDING_ROWS_BATCH_SYNC=false` (`#11425`), and GC deleting live files during concurrent repartitioning (`#11350`). Operators evaluating GreptimeDB should pin `>= v1.3.3` (or wait for `v1.4.0` GA) and keep `skip_wal` and `PENDING_ROWS_BATCH_SYNC=false` off for any critical telemetry.

## Concrete Recommendations for `developing-today/code` (`fleet`, Talos Homelab & Cloudflare R2)

1. **Standardize on Single-Binary `VictoriaMetrics` + `VictoriaLogs v1.57.0+` + `VictoriaTraces` on Talos Homelab**: On Threadripper Talos nodes with NVMe LINSTOR (`linstor-lvm-thin`), the Victoria stack delivers predictable sub-second ad-hoc log search, minimal RAM footprint (freeing memory for `KubeVirt`, `CloudNativePG`, and `SpiceDB`), and zero S3 egress latency—while shipping periodic snapshots/backups to Cloudflare R2 / Garage via Velero/VolSync.
2. **Avoid Loki for High-Cardinality Kubernetes / `id` / `fleet` Logs**: Given Loki's OOM cliff under high stream cardinality and brute-force scan cost on ad-hoc trace/request IDs, only choose Loki if an external team mandates Grafana-native object-store-only log retention with strictly bounded label sets.
3. **Evaluate `GreptimeDB v1.4.0` GA (Post-Beta) Specifically for Long-Retention R2 Analytics**: Once `v1.4.0` (`narthex` + Arrow Flight/GC durability fixes) reaches GA, GreptimeDB is a strong Rust-native candidate for unified SQL+PromQL archival telemetry directly on Cloudflare R2—complementing rather than immediately replacing VictoriaMetrics/VictoriaLogs for live alerting.
4. **Harden Ingest & Internal Endpoints on Talos**: Enforce `POST`-only internal/delete endpoints (`VictoriaLogs >= Oct 2026`), configure `maxDataSize` limits on compressed OTLP ingest, and prefer `glibc` container images over `musl` on many-core Threadripper nodes to avoid the 40-core contention wall.

## Verification Checklist for Future Homelab / `fleet` Observability PRs

- [ ] Deploy single-node `VictoriaLogs >= v1.57.0` (or `v1.52.5` LTS) and `VictoriaTraces` on Talos `linstor-lvm-thin` PVCs with explicit memory limits and `maxDataSize` ingest caps.
- [ ] Verify internal `/internal/*` and `/delete/*` endpoints are never exposed outside cluster-internal NetworkPolicies (Cilium).
- [ ] Benchmark `GreptimeDB v1.4.0` GA against Cloudflare R2 once released, verifying WAL durability (`skip_wal=false`, `PENDING_ROWS_BATCH_SYNC=true`) across forced pod kills.
