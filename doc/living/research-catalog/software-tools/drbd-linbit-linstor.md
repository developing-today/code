# DRBD, LINBIT & LINSTOR Software-Defined Replicated Block Storage

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `software-tool`
- **Lane:** `lane-4` (`databases-authz-infra`)
- **Tracking Issue(s):** `#1817`, `#1087`, `#1090`, `#20785`
- **Related Entries:** [`cozystack-talos-kubernetes.md`](cozystack-talos-kubernetes.md), [`xcp-ng.md`](xcp-ng.md), [`cockroachdb-spanner.md`](cockroachdb-spanner.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

**DRBD (Distributed Replicated Block Device)**, developed by **LINBIT**, is a Linux kernel-level block-storage replication driver ("network RAID-1") that mirrors raw block devices synchronously or asynchronously across cluster nodes. **LINSTOR** is LINBIT's open-source control plane (controller + per-node satellites) that automates LVM/ZFS thin-pool provisioning, DRBD9 mesh replication, and CSI/storage-driver integration for **Kubernetes** (via **Piraeus Operator** / Cozystack), **XCP-ng**, Proxmox, and OpenNebula.

## 2. Architecture / Mechanics / Specification

- **DRBD9 Replication Protocols**:
  - **Protocol A** (asynchronous — completes after local disk + TCP send buffer; lowest latency, risk of data loss on failover).
  - **Protocol B** (semi-synchronous — completes after peer memory receipt).
  - **Protocol C** (fully synchronous — completes only after remote disk write confirmation; zero RPO, bounded by network RTT).
- **Quorum & Split-Brain Prevention**: DRBD9 supports 3+ way replication and tie-breaker diskless nodes so minority partitions freeze I/O (`quorum`) rather than diverging into split-brain.
- **LINSTOR Control Plane**: Decoupled from the data path — if the LINSTOR controller restarts, existing DRBD9 data-plane volumes continue serving I/O uninterrupted.
- **Pending deep research**: DRBD9 vs Ceph RBD vs Longhorn vs OpenEBS Mayastor latency/IOPS benchmarks on NVMe/10GbE+, ZFS vs LVM-thin backing pools, Piraeus Operator CRD failure modes in Cozystack, and LINBIT open-source vs enterprise kernel-module packaging on Talos Linux.

## 3. State of the Art & Prior Art

Comparable to Ceph RBD, Longhorn, and OpenEBS Mayastor. Strengths: kernel-space data path yields significantly lower latency and CPU overhead than user-space Ceph/Longhorn for small 3–10 node clusters. Trade-offs: requires kernel module alignment (handled via Talos system extensions in Cozystack) and careful quorum/network-MTU tuning to prevent split-brain or LINSTOR DB desync.

## 4. Related Entities for Recursive Discovery

- [`cozystack-talos-kubernetes.md`](cozystack-talos-kubernetes.md) — Uses LINSTOR + DRBD (via Piraeus) as its primary replicated block storage layer.
- [`xcp-ng.md`](xcp-ng.md) — Supports XOSTOR (LINBIT LINSTOR/DRBD hyperconverged SR plugin for XCP-ng).
- `ceph-rbd-vs-linstor` (queued), `zfs-lvm-thin-storage-pools` (queued).

## Supplemental: Relevance to `developing-today/code`

- Core storage substrate for the basement Talos/Cozystack cluster (`#1817`, `#1087`, `#1090`), where 3–5 Threadripper nodes (`#1810`) need low-latency replicated block volumes for `etcd`, PostgreSQL, and KubeVirt VM disks without Ceph's RAM/OSD tax.
