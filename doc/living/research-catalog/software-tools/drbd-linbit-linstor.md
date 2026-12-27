# DRBD, LINBIT & LINSTOR Software-Defined Replicated Block Storage

- **Status:** `r2` (promoted primary-source research article)
- **Category:** `software-tool`
- **Lane:** `lane-4` (`databases-authz-infra`)
- **Tracking Issue(s):** `#1817`, `#1087`, `#1090`, `#20785`
- **Related Entries:** [`cozystack-talos-kubernetes.md`](cozystack-talos-kubernetes.md), [`xcp-ng.md`](xcp-ng.md), [`cockroachdb-spanner.md`](cockroachdb-spanner.md)
- **Last Updated:** `2026-12-27`
- **Next Refresh:** `2027-06-27`

## 1. Executive Summary

**DRBD (Distributed Replicated Block Device)**, developed by **LINBIT**, is a Linux kernel-space block replication driver ("network RAID-1") that mirrors raw block devices synchronously or asynchronously across cluster nodes, while **LINSTOR** is LINBIT's open-source control plane (`linstor-controller` + per-node `linstor-satellite`) that automates LVM-thin / ZFS volume provisioning, DRBD9 mesh replication, and CSI integration across Kubernetes (via the CNCF Sandbox **Piraeus Datastore** operator, `v2.12.0` as of September 2026), **Cozystack** on Talos Linux, and **XCP-ng** (`XOSTOR`) ([DRBD 9.0 User's Guide](https://linbit.com/drbd-user-guide/drbd-guide-9_0-en/), [Open Source Block Storage Comparison (Oct 2026)](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/)).

Because LINSTOR decouples its Java/REST control plane completely from the kernel-space DRBD9 data path, existing volumes continue serving NVMe-speed I/O even if the LINSTOR controller restarts. For small 3–5 node Threadripper homelab clusters (`#1817`, `#1087`, `#1090`), LINSTOR + DRBD9 delivers substantially lower latency and CPU/RAM overhead than user-space Ceph RBD or Longhorn—provided quorum tie-breakers, backing pools (LVM-thin vs. ZFS), and Talos kernel-module extensions are configured cleanly.

## 2. Architecture, History & Evolution

### 2.1 Control Plane vs. Kernel Data Plane

DRBD dates back to 2000 as a Linux kernel block driver; DRBD 9 generalized it from 2-node active/passive pairs into a multi-node replicated mesh (up to 32 nodes per resource) with automatic quorum and diskless client attachment ([DRBD 9.0 User's Guide](https://linbit.com/drbd-user-guide/drbd-guide-9_0-en/)). In Kubernetes via **Piraeus Operator** (CNCF Sandbox, `v2.12.0` released September 17, 2026), the architecture comprises four clean components ([Piraeus & Rook Ceph Benchmark — ITNEXT](https://itnext.io/kubernetes-storage-performance-comparison-rook-ceph-and-piraeus-datastore-linstor-e9bc2859a8f0), [Open Source Block Storage Comparison](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/)):

1. **`linstor-controller`**: Persists cluster topology, storage pools, and resource placement (in Kubernetes CRDs or an external DB); never sits in the block I/O path.
2. **`linstor-satellite`**: Runs on each storage/compute node, provisioning local LVM-thin or ZFS zvols and configuring kernel DRBD9 resources via `drbdadm`/`drbdsetup`.
3. **`linstor-csi-controller` & `linstor-csi-node`**: Translates Kubernetes `PersistentVolumeClaim`s into LINSTOR resources and mounts block devices (local replica when co-located, or diskless DRBD9 client over TCP/RDMA when scheduled on a non-replica node).
4. **`piraeus ha-controller`**: Monitors DRBD9 quorum/health directly and evicts/fails over StatefulSet pods faster than Kubernetes' default node-taint timeout.

### 2.2 DRBD9 Replication Protocols & Quorum Mechanics

- **Protocol A (Asynchronous)**: Local write completes as soon as data reaches local disk and the local TCP send buffer. Lowest write latency (useful for WAN DR), but risks losing in-flight writes on sudden primary failure.
- **Protocol B (Semi-Synchronous)**: Local write completes once the peer acknowledges receipt in memory.
- **Protocol C (Fully Synchronous — Default for HA/Databases)**: Local write completes only after both local and remote disks commit. Guarantees zero RPO, bounded strictly by 1x LAN RTT + NVMe flush latency.
- **Split-Brain Prevention (`quorum majority`)**: With 3 replicas—or 2 storage replicas plus a lightweight **diskless tie-breaker node** (`quorum majority`)—a minority partition automatically freezes I/O rather than accepting divergent writes, preventing split-brain corruption ([DRBD 9.0 User's Guide](https://linbit.com/drbd-user-guide/drbd-guide-9_0-en/), [Open Source Block Storage Comparison](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/)).

## 3. Comparative Matrix: LINSTOR/DRBD9 vs. Ceph RBD vs. Longhorn vs. Mayastor

| Dimension                       | LINSTOR + DRBD9 (Piraeus)                                                 | Rook Ceph RBD                                         | Longhorn                                          | OpenEBS Mayastor                                        |
| ------------------------------- | ------------------------------------------------------------------------- | ----------------------------------------------------- | ------------------------------------------------- | ------------------------------------------------------- |
| **Data Path**                   | Linux kernel space (`drbd` module)                                        | User-space OSD daemons (`BlueStore`)                  | User-space Go/C engine replicas                   | User-space SPDK NVMe-oF (pinned CPU cores)              |
| **Small-Cluster Latency & CPU** | Very low (~3% CPU on active nodes in Kbench tests)                        | Higher RAM/CPU floor (OSD + Mon + Mgr)                | Moderate-to-high write amplification              | Lowest raw NVMe latency, but dedicates pinned CPU cores |
| **3-Node Quorum & Failover**    | 2 replicas + 1 diskless tie-breaker (`quorum majority`) + `ha-controller` | Native 3-mon Paxos + 3x replication                   | 3x replicas (manager-driven)                      | 3x NVMe-oF replicas (etcd/control-plane)                |
| **Talos Linux Packaging**       | Requires `drbd` kernel system extension (native in Cozystack)             | Pure user-space + standard kernel `rbd`               | User-space + `iscsi-tools` extension              | Hugepages + NVMe-oF / SPDK tuning                       |
| **Best Homelab Fit**            | 3–5 node Threadripper cluster (`etcd`, Postgres, KubeVirt VMs)            | 6+ nodes needing unified block + object (S3) + CephFS | Simple dev clusters prioritizing UI over raw IOPS | Dedicated NVMe-only storage nodes with spare cores      |

## 4. Backing Pools, Benchmarks & Failure Modes

### 4.1 LVM-Thin vs. ZFS Backing Pools

- **LVM-Thin (`lvmthin`)**: Lowest CPU/RAM overhead and highest random 4K IOPS for database workloads (`CockroachDB`, `PostgreSQL`, `etcd`) that already perform their own checksumming and WAL durability.
- **ZFS (`zfsthin`)**: Adds end-to-end block checksumming, transparent LZ4 compression, and instant send/receive snapshots—ideal for KubeVirt VM disks and general workloads—at the cost of ARC memory tuning and slightly higher write latency on sync-heavy DBs.

### 4.2 Published Benchmarks & Operational Failure Modes

- **Benchmark context**: Independent Kubernetes Kbench (`0.1.0`) testing comparing Piraeus Datastore `2.5.1` (DRBD `9.2.10`) against Rook Ceph `1.14.6` (Ceph `18.2.2`) on identical HPE DL360 Gen10 nodes reported dramatically higher IOPS and lower latency for LINSTOR/DRBD9 (up to `40x` on select small-cluster tests) with ~`3%` CPU utilization (~1 core) and ~`200 MB/s` (~`1.6 Gbps`) replication throughput ([ITNEXT Kbench Comparison](https://itnext.io/kubernetes-storage-performance-comparison-rook-ceph-and-piraeus-datastore-linstor-e9bc2859a8f0)).
- **Failure Mode 1 — Kernel module skew on Talos upgrades**: Because DRBD9 is an out-of-tree Linux kernel module (the in-tree Linux kernel only ships DRBD 8.4), upgrading Talos Linux without matching the `drbd` system extension version breaks satellite startup. Using **Cozystack** or a pinned Talos Image Factory schematic eliminates module drift.
- **Failure Mode 2 — Network MTU & replication saturation**: Running unisolated DRBD9 resyncs over a shared 1GbE management NIC can starve `etcd` heartbeats. Isolate DRBD9 replication onto a dedicated Cilium Multi-Pool IPAM CIDR or 10GbE+ VLAN with jumbo frames (`MTU 9000`) and rate-limited resync (`c-max-rate`).
- **Failure Mode 3 — LINSTOR CRD/DB desync**: Never manually delete backing LVM/ZFS volumes behind LINSTOR's back; always decommission via `linstor resource delete` or Kubernetes PVC deletion so satellite metadata stays coherent.

## 5. Evidence Classification

- **Verified Facts**:
  - DRBD 9 supports `quorum majority` with diskless tie-breaker nodes and asynchronous/semi-synchronous/synchronous replication; Piraeus is the upstream open-source Kubernetes project for LINSTOR usable without a LINBIT commercial license ([DRBD 9.0 User's Guide](https://linbit.com/drbd-user-guide/drbd-guide-9_0-en/)).
  - Piraeus Datastore (CNCF Sandbox, `v2.12.0` released September 17, 2026) deploys `linstor-controller`, `linstor-satellite`, `linstor-csi-controller`/`node`, and `piraeus ha-controller` for accelerated failover ([ITNEXT Kbench Comparison](https://itnext.io/kubernetes-storage-performance-comparison-rook-ceph-and-piraeus-datastore-linstor-e9bc2859a8f0), [Open Source Block Storage Comparison](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/)).
- **Vendor / Upstream Claims**:
  - LINBIT claims ~3 million LINSTOR users globally ([ITNEXT Kbench Comparison](https://itnext.io/kubernetes-storage-performance-comparison-rook-ceph-and-piraeus-datastore-linstor-e9bc2859a8f0)).
  - Independent Kbench (`0.1.0`) testing on DL360 Gen10 hardware reported up to `40x` performance advantages for Piraeus/DRBD `9.2.10` over Rook Ceph `18.2.2` in specific 60 GB test profiles ([ITNEXT Kbench Comparison](https://itnext.io/kubernetes-storage-performance-comparison-rook-ceph-and-piraeus-datastore-linstor-e9bc2859a8f0)).
- **Speculation / Open Engineering Questions**:
  - Exact 4K random-write p99 latency on the basement Threadripper NVMe + 10GbE/25GbE Talos cluster comparing `lvmthin` vs. `zfsthin` under Cilium `1.20` encrypted overlay has not yet been measured locally.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Fleet` & Homelab (`#1817`, `#1087`, `#1090`)**: Primary replicated block substrate for the 3–5 node Threadripper Talos/Cozystack cluster, backing `etcd`, PostgreSQL/`CockroachDB`, `SpiceDB`, and KubeVirt VMs without Ceph's RAM/OSD overhead.
- **`id` & `Super`**: Provides zero-RPO (`Protocol C` + `quorum majority`) persistent volumes for self-hosted relay nodes, search indexes, and metadata databases.
- **`Launchpad`**: Fast local LVM-thin/ZFS snapshots speed up reproducible Nix/OCI build-cache volumes and artifact mirrors across cluster nodes.
- **`Roc`**: Provides fast, isolated scratch/cache block volumes for parallel `Fleet` Roc compiler and test workers.

## 7. Primary Citations & Cross-Links

- [DRBD 9.0 User's Guide — LINBIT](https://linbit.com/drbd-user-guide/drbd-guide-9_0-en/)
- [Kubernetes Storage Performance Comparison: Rook Ceph and Piraeus Datastore (LINSTOR) — ITNEXT](https://itnext.io/kubernetes-storage-performance-comparison-rook-ceph-and-piraeus-datastore-linstor-e9bc2859a8f0)
- [Open Source Block Storage: vSAN Alternatives Compared (Piraeus `2.12.0`, Oct 2026)](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/)
- Related catalog entries:
  - [`cozystack-talos-kubernetes.md`](cozystack-talos-kubernetes.md)
  - [`xcp-ng.md`](xcp-ng.md)
  - [`cockroachdb-spanner.md`](cockroachdb-spanner.md)
