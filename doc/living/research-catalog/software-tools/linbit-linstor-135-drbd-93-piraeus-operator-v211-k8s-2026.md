---
slug: linbit-linstor-135-drbd-93-piraeus-operator-v211-k8s-2026
title: "LINBIT LINSTOR 1.35.3, DRBD 9.3.4 & CNCF Piraeus Operator v2.11 (2026): Replicated Block & RWX Storage for Kubernetes"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - talos-linux-homelab-piraeus-linstor-drbd.md
  - xostor-vs-ceph-vs-linstor-homelab-clusters.md
  - ../crosscutting/latency-ladder.md
---

# LINBIT `LINSTOR 1.35.3`, `DRBD 9.3.4` & CNCF `Piraeus Operator v2.11` (2026): Replicated Block & RWX Storage for Kubernetes

## Summary

The **LINBIT `LINSTOR` + `DRBD 9`** stack—packaged for Kubernetes via the CNCF **`Piraeus Operator`** (`v2.11` series in 2026)—provides kernel-level synchronous/asynchronous block replication over local **LVM** or **ZFS** pools without Ceph's heavy OSD/MON RAM tax. Recent 2026 releases (`LINSTOR 1.35.3`, `LINSTOR CSI 1.13.2`, `DRBD 9.3.4`, `kTLS-utils 1.5.0`) hardened production day-2 operations with evacuation rate-limiting, automatic TLS rotation, RWX `fsGroupPolicy: File`, and HA Controller failover fixes.

## Architecture & Evolution

- **Control Plane vs. Data Plane Separation**:
  - **LINSTOR Controller + Satellites** manage volume placement over host LVM/ZFS pools, while **DRBD 9** handles kernel-space block replication and **`drbd-reactor`** + the **HA Controller** automate failover.
- **2026 `Piraeus Operator` Release Highlights (`v2.11` & patches)**:
  - **Component Baseline**: Requires Kubernetes **`v1.30+`**, shipping **LINSTOR `1.35.3`**, **LINSTOR CSI `1.13.2`**, **DRBD `9.3.4`**, `kTLS-utils 1.5.0`, and Ubuntu `26.04` module-loader support.
  - **Operational Resilience**: Added `LinstorCluster.spec.maxConcurrentEvacuations` to prevent simultaneous drain storms, custom `lvcreate`/`zpool create` arguments on pool creation, default multi-node pod spreading for faster failover, automatic `drbd-reactor` container restart if its metrics endpoint hangs, and full live TLS certificate rotation across components.
  - **RWX & Snapshots**: Set `fsGroupPolicy: File` on the `CSIDriver` (enabling `fsGroup` on ReadWriteMany filesystem volumes via `no_root_squash` NFS), fixed an HA Controller bug that could accidentally trigger failover during snapshot creation, and improved incremental S3 snapshot shipping.

## Design Trade-Offs & Failure Modes

- **Host Kernel Module Dependency**: DRBD 9 requires matching kernel modules (via the DRBD Module Loader DaemonSet or pre-baked host/Talos extensions—if the loader is disabled, required host modules must be explicitly present).
- **Upgrade & RBAC Sensitivity**: Cleaned-up RBAC now defaults to cluster-wide secret read permissions (check upgrade guides when using S3 backups), and a regression briefly broke node evacuation after switching to LINSTOR `1.33+` before being patched in May 2026.

## Cross-Platform, Wasm & Android Implications

- Strictly Linux kernel-space (`x86_64` / `aarch64`) cluster storage; pairs directly with bare-metal Kubernetes, Talos Linux extensions, and XCP-ng (`XOSTOR`).

## Concrete Relevance to `developing-today/code`

- **3-Node Homelab Storage (`fleet`, Threadripper Cluster)**: **[LINSTOR + DRBD (`Piraeus` / `XOSTOR`)](xostor-vs-ceph-vs-linstor-homelab-clusters.md)** delivers near-local NVMe latency and low RAM overhead for CockroachDB/Postgres/VM disks on a small 3-node cluster where Ceph's daemon overhead is disproportionate.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: LINSTOR `1.35.2`/`1.35.3`, LINSTOR CSI `1.13.1`/`1.13.2`, DRBD `9.3.4`, `kTLS-utils 1.5.0`, K8s `v1.30` minimum, `maxConcurrentEvacuations`, `lvcreate`/`zpool create` pool args, `fsGroupPolicy: File` + `no_root_squash`, automatic TLS rotation, `drbd-reactor` metrics restart, HA Controller snapshot-failover fix, May 2026 evacuation fix, and Ubuntu `26.04` loader are verified from `github.com/piraeusdatastore/piraeus-operator/releases` and `linbit.com/blog` (Sep 2026).

## Primary Citations

- [GitHub — `piraeusdatastore/piraeus-operator` Releases (`v2.11` / LINSTOR `1.35.3` / DRBD `9.3.4`, 2026)](https://github.com/piraeusdatastore/piraeus-operator/releases)
- [LINBIT Blog — LINSTOR in Kubernetes & CNCF Piraeus Roundup (Sep 4, 2026)](https://linbit.com/blog/meet-linbit-at-kubecon-north-america-2026-a-linstor-in-kubernetes-development-roundup/)
- [Mr.PlanB — LINSTOR Virtualization Storage Ledger 2026 Scorecard](https://www.mrplanb.com/reports/virtualization-storage-ledger-2026/linstor)
