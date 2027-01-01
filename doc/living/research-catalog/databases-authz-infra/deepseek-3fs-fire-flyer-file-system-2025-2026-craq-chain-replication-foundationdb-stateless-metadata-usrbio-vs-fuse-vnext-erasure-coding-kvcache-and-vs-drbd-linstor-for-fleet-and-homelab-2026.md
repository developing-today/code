# DeepSeek `3FS` (Fire-Flyer File System, 2025–2026): CRAQ Chain Replication, Stateless FoundationDB Metadata, `USRBIO` vs. FUSE Spin-Lock Bottlenecks, `vnext` Erasure Coding & KVCache Chunk API, and Comparison vs. DRBD/LINSTOR for Fleet & Homelab

- **Status**: Living research catalog entry (`r2`)
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Program / Tracking Refs**: `Refs #20785`
- **Snapshot Date**: 2027-01-01
- **Primary Repository**: [`deepseek-ai/3FS`](https://github.com/deepseek-ai/3fs) (`C++` + `Rust`, InfiniBand/RoCE RDMA, `FoundationDB 7.1+`, `libfuse >= 3.16.1`)

---

## 1. Executive Summary

Open-sourced by DeepSeek AI in early 2025 and substantially evolved on its **`vnext`** branch through 2026, the **Fire-Flyer File System (`3FS`)** is a disaggregated, all-NVMe, RDMA-native parallel distributed filesystem purpose-built for random-read AI dataloading, bursty parallel checkpointing, and petabyte-scale LLM **KVCache** serving ([`deepseek-ai/3FS` GitHub](https://github.com/deepseek-ai/3fs), [`3FS/README.md`](https://github.com/deepseek-ai/3FS/blob/main/README.md)).

Rather than building a monolithic distributed metadata consensus layer from scratch, `3FS` separates its control and data planes cleanly:

1. **Stateless Metadata Services** backed by **[FoundationDB](./foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md)** (`7.1+`) ACID transactions (`fstat`/`lookup`/`listdir` as read-only txns; `create`/`link`/`unlink`/`rename` as read-write txns with automatic conflict retry) ([`3FS/docs/design_notes.md`](https://github.com/deepseek-ai/3FS/blob/main/docs/design_notes.md)).
2. **CRAQ (Chain Replication with Apportioned Queries)** over NVMe SSDs and InfiniBand/RoCE RDMA—delivering **strong consistency** while letting reads fan out across **all** replicas in a chain to saturate aggregate flash and bisection network bandwidth.
3. **Dual Client Interfaces (`FUSE` vs. `USRBIO` & Native Chunk API)**: While FUSE provides POSIX drop-in usability, DeepSeek's profiling proves Linux FUSE caps at **~400K 4 KiB reads/s** due to kernel spin-lock contention and kernel-user copies, motivating **`USRBIO`** (user-space ring-based I/O) and `vnext`'s direct **KVCache chunk client** + **Erasure Coding (EC)** ([`3FS/docs/design_notes.md`](https://github.com/deepseek-ai/3FS/blob/main/docs/design_notes.md), [`deepseek-ai/3FS`](https://github.com/deepseek-ai/3fs)).

For **Fleet**, **Super**, and Drew's **homelab**, `3FS` is **not** a drop-in replacement for block-level **DRBD/LINSTOR** on Talos Kubernetes (given its RDMA + FoundationDB + cluster-scale operational footprint), but its **stateless-metadata-over-FDB**, **declustering chain-table recovery**, and **FUSE-vs-ring-I/O** lessons directly inform high-throughput storage architecture.

---

## 2. Architecture & Design Mechanics

### 2.1 Four-Component Disaggregated Design

Every `3FS` deployment consists of four services communicating over an **RDMA fabric (InfiniBand or RoCE)** ([`3FS/docs/design_notes.md`](https://github.com/deepseek-ai/3FS/blob/main/docs/design_notes.md)):

- **Cluster Manager**: Tracks live membership and target health via heartbeats from metadata and storage services, maintaining local target state in memory and orchestrating chain transitions when storage targets or SSD media go offline.
- **Stateless Metadata Service**: Horizontally scalable stateless processes translating POSIX namespace operations into **FoundationDB** transactions. If any metadata node fails, clients seamlessly fail over to another metadata node with zero state reconstruction.
- **Storage Service (CRAQ + Chunk Store)**: Splits files into equal-sized chunks striped across chains of NVMe targets. Writes serialize at the **chain head** via per-chunk locks and propagate down the chain over RDMA Read/Write (aborting cleanly on RDMA timeout if a predecessor fails); reads are served from **any clean replica** ("write-all, read-any"). For small files, dynamic stripe width starts at **16 chains** and doubles only as files grow, avoiding 200-chain length-query or deletion fan-out.
- **Clients (`FUSE`, `USRBIO`, Native & `vnext` KVCache)**: Standard POSIX apps mount via `libfuse` (`>= 3.16.1`), whereas latency- and throughput-critical workloads use `USRBIO` (shared-memory ring I/O with a dedicated `fio` engine) or `vnext`'s native chunk-API KVCache client.

### 2.2 Balanced Chain-Table Declustering & Recovery

In naive 3-replica chain placement, losing SSD `A` dumps 100% of `A`'s read load onto its two chain neighbors (`B`, `C`), saturating them for hours while the replacement SSD syncs. `3FS` solves this by **declustering chains across every peer SSD** in the target pool so losing `A` spreads redirected read traffic evenly (e.g., `1/5` per peer in a 6-SSD group). During recovery, the recovering target issues `dump-chunkmeta` to its successor, diffs chunk metadata, and pulls only missing/stale chunks via full-chunk-replace writes under chunk locks ([`3FS/docs/design_notes.md`](https://github.com/deepseek-ai/3FS/blob/main/docs/design_notes.md)).

### 2.3 `vnext` Evolution (2026): Erasure Coding & Direct KVCache Chunk API

Compared with the initial `main` release (3× CRAQ replication and file-based KVCache), `deepseek-ai/3FS`'s **`vnext`** branch introduces ([`deepseek-ai/3FS` GitHub](https://github.com/deepseek-ai/3fs)):

- **Erasure Coding (EC)** to cut raw flash capacity overhead for petabyte-scale cold/warm datasets and KVCache tiers.
- **Dedicated KVCache Client** bypassing POSIX file metadata to talk directly to storage services via the chunk API.

---

## 3. Benchmarks & Production Telemetry (Vendor-Reported)

All performance figures below are **DeepSeek vendor-reported** measurements from [`deepseek-ai/3FS`](https://github.com/deepseek-ai/3fs) and [`3FS/README.md`](https://github.com/deepseek-ai/3FS/blob/main/README.md):

| Workload / Benchmark                       | Cluster Hardware                                                                               | Measured Result                                                                                                                                                                          |
| ------------------------------------------ | ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Read Stress Test (Original `main`)**     | 180 storage nodes (2×200 Gbps IB + 16×14 TiB NVMe each), 500+ clients (1×200 Gbps IB)          | **~6.6 TiB/s** aggregate read throughput (with background training traffic)                                                                                                              |
| **240-Node Production Training (`vnext`)** | 240 nodes (96-core CPU, 12×96 GB DDR5-6400, 20×30.72 TB PCIe 5.0×4 SSDs, 2×400 Gbps RDMA)      | Read: **0.96 TiB/s avg / 4.67 TiB/s peak**; Write: **0.25 TiB/s avg / 3.23 TiB/s peak** (~3 TiB/s 6 s checkpoint bursts every 20 min)                                                    |
| **300-Node Production KVCache (`vnext`)**  | 300 nodes storing **~100 PiB** of LLM KVCache                                                  | Read: **6.3 TiB/s avg / 10.8 TiB/s peak** (**14.7 ms median latency**); Write: **530 GiB/s avg / 858 GiB/s peak**; **95.0%** (V4-Flash) / **97.6%** (V4-Pro) hit rates; 2.7–7.7 day TTLs |
| **SmallPond GraySort**                     | 25 storage nodes (2×400 Gbps NICs) + 50 compute nodes (192 cores, 2.2 TiB RAM, 1×200 Gbps NIC) | **110.5 TiB** sorted across 8,192 partitions in **30 min 14 s** (**3.66 TiB/min**)                                                                                                       |
| **FUSE 4 KiB Random Read Ceiling**         | Linux FUSE client profiling                                                                    | Caps at **~400K 4 KiB reads/s** due to kernel spin-lock contention + memory copies                                                                                                       |

---

## 4. Operational Constraints, Failure Modes & Comparison vs. DRBD/LINSTOR

### 4.1 Hard Operational Constraints

1. **RDMA & Heavy Build Footprint**: Designed for InfiniBand/RoCE data-center fabrics; even compiling `3FS` (`RelWithDebInfo` with tests, 8 parallel jobs) requires ~**32 GiB RAM** and **60 GiB free disk**, plus `FoundationDB 7.1+`, `libfuse 3.16.1+`, and `Rust >= 1.75` (`1.85+` recommended) ([`deepseek-ai/3FS`](https://github.com/deepseek-ai/3fs), [`3FS/README.md`](https://github.com/deepseek-ai/3FS/blob/main/README.md)).
2. **Compiler-Pinned Shuffle Determinism (`HF3FS_SHUFFLE_METHOD`)**: `3FS` requires pinning `HF3FS_SHUFFLE_METHOD` (`g++10`, `g++11`, or `stdshuffle`) permanently for the lifetime of an existing cluster—changing the C++ standard library shuffle algorithm across upgrades breaks deterministic chain/target placement ([`deepseek-ai/3FS`](https://github.com/deepseek-ai/3fs)).
3. **FoundationDB Dependency**: Metadata availability and tail latency are strictly bound to operating a healthy, tuned FoundationDB cluster alongside `3FS`.

### 4.2 Comparison vs. DRBD/LINSTOR & Cozystack for Fleet / Homelab

| Dimension                     | DeepSeek `3FS` (`vnext`)                                                    | DRBD `9.35` + LINSTOR ([DRBD/LINSTOR](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md))                                                                                                        |
| ----------------------------- | --------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Storage Abstraction**       | Disaggregated POSIX/USRBIO parallel filesystem + chunk KVCache              | Replicated kernel block device (CSI volumes for Kubernetes/Talos)                                                                                                                                                    |
| **Consistency / Replication** | **CRAQ** (write-all, read-any across all replicas) + `vnext` Erasure Coding | Synchronous/async block replication + quorum witness ([DRBD 9.35](./drbd-935-variable-bitmap-granularity-resync-without-replication-cbt-and-windrbd-1215-dec-2026-linbit-sds-for-talos-linstor-and-homelab-2026.md)) |
| **Metadata Store**            | External **FoundationDB 7.1+** cluster                                      | LINSTOR controller DB (SQLite/etcd/k8s CRD)                                                                                                                                                                          |
| **Network Requirement**       | InfiniBand / RoCE RDMA                                                      | Standard Ethernet TCP/IP or NVMe/TCP                                                                                                                                                                                 |
| **Sweet Spot**                | Multi-node GPU training clusters, petabyte KVCache, parallel analytics      | Homelab/Fleet Talos Kubernetes stateful volumes, databases (CNPG), VMs ([Cozystack](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md))                          |

---

## 5. Concrete Relevance to Fleet, Super & Homelab

1. **Keep DRBD/LINSTOR for Talos/Kubernetes Stateful Block Volumes**: `3FS`'s RDMA + FoundationDB + cluster-pinned `HF3FS_SHUFFLE_METHOD` operational surface is overkill for a 3-node Threadripper homelab or general Fleet stateful services. Continue using DRBD/LINSTOR (with thin-provisioning zeroing hygiene per [Cloudflare Containers `dm-thin` Hardening](./cloudflare-containers-sep-2026-dm-thin-skip-block-zeroing-cross-tenant-disk-exposure-firecracker-and-lvm-thin-linstor-hardening-2026.md)).
2. **Adopt `3FS`'s Architectural Patterns in Custom Fleet Storage Services**:
   - **Stateless Metadata Over Transactional KV**: Decoupling stateless POSIX/object metadata gateways from an ACID KV backend (FoundationDB / PostgreSQL) simplifies failover and horizontal read scaling.
   - **Bypass FUSE Above 100K–400K IOPS**: DeepSeek's FUSE spin-lock measurement (~400K 4 KiB reads/s ceiling) is a concrete threshold for deciding when Fleet/Nix/artifact caches should expose a direct user-space ring/RPC client instead of relying solely on FUSE mounts.
   - **Declustering Recovery**: When designing multi-disk storage pools, pair every drive across all peers to avoid two-neighbor read-saturation cascades during multi-hour SSD rebuilds.

---

## 6. Related Entries in This Catalog

- [FoundationDB `7.3`–`8.0` (2025–2026): Deterministic Simulation, Redwood & Version Vectors](./foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md)
- [DRBD `9.35`, LINSTOR Quorum Split-Brain & NVMe/TCP Benchmarks](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)
- [DRBD `9.35` Variable Bitmap Granularity, CBT & WinDRBD (Dec 2026)](./drbd-935-variable-bitmap-granularity-resync-without-replication-cbt-and-windrbd-1215-dec-2026-linbit-sds-for-talos-linstor-and-homelab-2026.md)
- [Cozystack `1.7`–`1.8`, LINSTOR, Talos `1.14` & DRBD/ZFS Gotchas](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)
- [Cloudflare Containers (Sep 2026) `dm-thin` Skip-Block-Zeroing & LINSTOR Hardening](./cloudflare-containers-sep-2026-dm-thin-skip-block-zeroing-cross-tenant-disk-exposure-firecracker-and-lvm-thin-linstor-hardening-2026.md)
- [PostgreSQL `18`–`19` (2025–2026): Async I/O, `REPACK CONCURRENTLY` & `WAIT FOR LSN`](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md)

## 7. Primary Sources

- DeepSeek Official Repository & Design Docs — [`deepseek-ai/3FS` (`vnext` Erasure Coding, KVCache Chunk Client & Production Telemetry)](https://github.com/deepseek-ai/3fs), [`3FS/README.md` (`main` 6.6 TiB/s Read Stress & SmallPond GraySort Benchmarks)](https://github.com/deepseek-ai/3FS/blob/main/README.md), and [`3FS/docs/design_notes.md` (CRAQ, FoundationDB Metadata, FUSE 400K IOPS Bottleneck & Declustering Recovery)](https://github.com/deepseek-ai/3FS/blob/main/docs/design_notes.md).
- Secondary Technical Analysis — [WinBuzzer — DeepSeek Open-Sources `3FS` (Apr 2025)](https://winbuzzer.com/2025/04/20/deepseeks-open-source-3fs-distributed-file-system-promises-efficiency-and-better-scaling-for-ai-workloads-xcxwbn/) and [John's Blog — AI Training Storage I/O & `3FS` Architecture Comparison (Jul 2026)](https://johng.cn/ai/infra/ai-storage-io-profile-and-parallel-fs-architecture).
