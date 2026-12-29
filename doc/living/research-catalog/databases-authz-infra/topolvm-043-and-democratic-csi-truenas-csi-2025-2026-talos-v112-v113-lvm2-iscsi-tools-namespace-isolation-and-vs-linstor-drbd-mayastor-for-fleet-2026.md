# `TopoLVM` `v0.43.0` and `democratic-csi` / `truenas-csi` on Talos Linux (`v1.12.5`–`v1.13.6`, 2025–2026): LVM2 Extension Gaps, `iscsi-tools` Mount-Namespace Isolation, and Storage Tiering vs. LINSTOR/DRBD for `fleet`

- **Catalog lane**: Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Tracking issues**: Refs #20785
- **Last verified**: 2026-12-29
- **Primary targets**: Talos Linux bare-metal clusters (`fleet`, homelab Threadripper nodes), LINSTOR/DRBD storage tiering, application-replicated databases (CockroachDB, CloudNativePG, Valkey, NATS), and external TrueNAS ZFS appliances

## 1. Executive Summary

Running stateful workloads on immutable **Talos Linux** clusters forces an explicit choice between three distinct Kubernetes CSI storage tiers: **local capacity-aware block storage** (**`TopoLVM`**), **external NAS-backed ZFS/iSCSI/NFS storage** (**`democratic-csi`** or first-party **`truenas-csi`**), and **in-cluster synchronous replicated block storage** (**LINBIT LINSTOR/DRBD** or OpenEBS Mayastor). While LINSTOR/DRBD is well suited to single-instance workloads needing automatic node failover, applying synchronous block replication underneath already-replicated distributed databases (CockroachDB, Citus, NATS JetStream, Valkey) doubles write amplification and tail latency.

In 2025–2026, two concrete operational realities on Talos Linux govern whether **`TopoLVM v0.43.0`** (`topolvm-chart-v17.4.0`, Nov/Dec 2026; Kubernetes `1.34`–`1.36`) and **`democratic-csi` / `truenas-csi`** belong in `fleet` clusters:

1. **`TopoLVM` on Talos lacks an official `siderolabs/lvm2` system extension**: Operators must either bake a custom extension or run privileged `lvmd` containers (`lvmdEmbedded: true`, `LVM_SYSTEM_DIR=/tmp`, `/run/topolvm` kubelet `extraMounts`), and manage disk-selection safety carefully so `devicePattern` rules never collide with Rook/LINSTOR or OS disks ([`topolvm/topolvm` Releases](https://github.com/topolvm/topolvm/releases), [`siderolabs/talos` Discussion #12578](https://github.com/siderolabs/talos/discussions/12578), [OneUptime Mar/May 2026](https://oneuptime.com/blog/post/2026-03-03-set-up-topolvm-on-talos-linux/view)).
2. **Post-Talos-`v1.12.5` `iscsi-tools` mount-namespace isolation broke naive iSCSI CSI setups**: `siderolabs/iscsi-tools` now runs `iscsid` inside its own mount namespace with `iscsiadm` at `/usr/local/sbin/iscsiadm` rather than PID 1's rootfs. `democratic-csi` handles this via its `ISCSIADM_HOST_STRATEGY` knob, whereas first-party `ghcr.io/truenas/truenas-csi` (`csi.truenas.io` on Talos `v1.13.6` + TrueNAS Goldeye `25.10`) requires a dynamic `$(pidof iscsid)` `postStart` namespace wrapper to avoid `exit 127` attach failures ([TrueNAS Forums Jul 20, 2026](https://forums.truenas.com/t/enabling-iscsi-block-storage-on-truenas-csi-talos-v1-13-6-truenas-goldeye/67018), [wazaari.dev Sep 29, 2025](https://wazaari.dev/blog/truenas-talos-democratic-csi)).

## 2. Architecture Comparison: `TopoLVM` vs. `democratic-csi` / `truenas-csi` vs. LINSTOR/DRBD

| Dimension | `TopoLVM` (`v0.43.0`, Nov 2026) | `democratic-csi` / `truenas-csi` (`csi.truenas.io`) | LINBIT LINSTOR + DRBD 9 |
| --- | --- | --- | --- |
| **Storage Topology** | Node-local LVM2 VG / thin pool (`ext4`, `xfs`, `btrfs`, raw block) | External ZFS / TrueNAS appliance over iSCSI, NFSv3/v4, or NVMe-oF | In-cluster synchronous multi-node replicated block storage |
| **Replication & Failover** | **None** (relies on application-level replication or VolSync backup) | Appliance-level RAIDZ + ZFS snapshots; **NAS is a single point of failure** unless HA | Synchronous 2–3-way DRBD replication with quorum & automatic pod failover |
| **Scheduling & Capacity** | CSI `1.5.0`, `CSIStorageCapacity` tracking (`WaitForFirstConsumer`), online PVC resize, thin snapshots | Central pool capacity; supports `RWO` (iSCSI) and `RWX` (NFS) | Topology-aware placement (diskful/diskless satellites), online resize, snapshots |
| **Talos Linux Requirements** | Custom `lvm2` extension or privileged `lvmd` (`LVM_SYSTEM_DIR=/tmp`, `/run/topolvm` `extraMount`, privileged PSA) | `siderolabs/iscsi-tools` Image Factory extension + `/etc/iscsi` kubelet `extraMount` + `iscsid` mount-namespace handling | Talos DRBD kernel module extension (or mainline Linux 7.5+ DRBD) + LINSTOR satellites |
| **Kubernetes Support** | `1.34`, `1.35`, `1.36` (`x86`, `arm64`, `ppc64le`, `s390x`) | Verified on Kubernetes `1.36.2` / Talos `v1.13.6` + TrueNAS Goldeye `25.10` | Current Kubernetes & Talos releases (via Piraeus Operator) |
| **Best Fit in `fleet`** | CockroachDB, Citus, Valkey, NATS JetStream, local build caches | Shared `RWX` media/artifacts, single-writer homelab apps backed by TrueNAS ZFS | Non-replicated stateful services (Postgres single-primary, Forgejo, auth DBs) needing node HA |

Sources: [`topolvm/topolvm`](https://github.com/topolvm/topolvm), [`topolvm/topolvm` Releases](https://github.com/topolvm/topolvm/releases), [`siderolabs/talos` Discussion #12578](https://github.com/siderolabs/talos/discussions/12578), [`democratic-csi/democratic-csi`](https://github.com/democratic-csi/democratic-csi), [wazaari.dev Talos + TrueNAS guide](https://wazaari.dev/blog/truenas-talos-democratic-csi), and [TrueNAS Forums Talos v1.13.6 + `truenas-csi` field guide](https://forums.truenas.com/t/enabling-iscsi-block-storage-on-truenas-csi-talos-v1-13-6-truenas-goldeye/67018).

## 3. Operational Deep Dive & Failure Modes on Talos Linux

### 3.1 `TopoLVM v0.43.0` on Talos: Capacity-Aware Local Storage & Disk-Ownership Risks
- **Why `TopoLVM` beats plain `hostPath` / LocalPV**: Plain hostPath volumes provide no per-PVC quota isolation (one runaway pod can fill a node's root/data disk) and cannot inform the Kubernetes scheduler which node actually has free NVMe capacity. `TopoLVM` publishes `CSIStorageCapacity` objects per topology segment (`WaitForFirstConsumer`), enforces hard logical-volume limits, supports online PVC expansion, and unlocks thin-pool snapshots (`overprovision-ratio`, e.g., for `VolSync` backups) ([OneUptime Mar/May 2026](https://oneuptime.com/blog/post/2026-03-03-set-up-topolvm-on-talos-linux/view), [TrueCharts TopoLVM guide](https://truecharts.org/guides/clustertool/csi/topolvm/)).
- **The Talos `lvm2` gap & disk-collision hazard**: As documented in [`siderolabs/talos` Discussion #12578](https://github.com/siderolabs/talos/discussions/12578), `siderolabs/lvm2` does not ship as an official Talos system extension. Running third-party disk-watcher or `devicePattern` regexes on nodes that also host Rook/Ceph or LINSTOR creates a real risk of running `pvcreate` over a live OSD or OS partition. Until Talos ships a declarative `LVMVolumeGroupConfig` analogous to `UserVolumeConfig`, operators must isolate dedicated physical/virtual disks strictly by serial/WWN and keep `topolvm-system` labeled `pod-security.kubernetes.io/enforce: privileged` with `topolvm.io/webhook: ignore`.

### 3.2 `democratic-csi` vs. First-Party `truenas-csi` on Talos `v1.12.5`–`v1.13.6`
- **API-only provisioning vs. SSH**: Modern `democratic-csi` setups on TrueNAS use an API-only token (`k8sadmin` with `nologin` shell) rather than SSH ZFS execution, supporting both NFSv3/v4 (`RWX`) and iSCSI (`RWO`) with ZFS snapshots ([wazaari.dev Sep 2025](https://wazaari.dev/blog/truenas-talos-democratic-csi)).
- **Critical post-Talos-`v1.12.5` `iscsiadm` failure mode (`exit 127`)**: In Talos `v1.12.5+` (verified through `v1.13.6` / Kubernetes `v1.36.2`), the `siderolabs/iscsi-tools` extension isolates `iscsid` in its own mount namespace and places `iscsiadm` at `/usr/local/sbin/iscsiadm` inside that namespace—invisible to PID 1's rootfs ([TrueNAS Forums Jul 20, 2026](https://forums.truenas.com/t/enabling-iscsi-block-storage-on-truenas-csi-talos-v1-13-6-truenas-goldeye/67018)):
  - **Worker config requirement**: Patch worker MachineConfigs with an `extraMount` binding `/etc/iscsi` (`bind`, `rshared`, `rw`).
  - **Driver divergence**: `democratic-csi` exposes `ISCSIADM_HOST_STRATEGY` natively to bridge into `iscsid`'s namespace. First-party `ghcr.io/truenas/truenas-csi` (`csi.truenas.io`) does **not** honor `ISCSIADM_HOST_STRATEGY`; it requires a `postStart` wrapper script that dynamically resolves `$(pidof iscsid)` on every call (never caching PID at startup, which goes stale after `iscsid` restarts) and matches TrueNAS's exact `iscsi.global.basename` (`midclt call iscsi.global.config | jq '.basename'`).

## 4. Concrete Recommendations for `developing-today/code` (`fleet` & Homelab)

1. **Adopt a two-tier Talos storage split instead of one-size-fits-all CSI**:
   - **Tier 1 (Zero-amplification local NVMe via `TopoLVM` thin/thick VGs)**: Back already-replicated distributed systems (CockroachDB, Citus shards, Valkey clusters, NATS JetStream, Nix/Cargo build caches) with `TopoLVM` `WaitForFirstConsumer` + `CSIStorageCapacity` tracking so each node gets full NVMe IOPS without DRBD network round-trips.
   - **Tier 2 (Cluster-HA block via LINSTOR/DRBD 9, or NAS-backed `RWX` via `democratic-csi`)**: Reserve LINSTOR/DRBD for single-instance critical services that need automatic failover across Talos workers, and use `democratic-csi` API-only NFS/iSCSI only where an external TrueNAS ZFS pool is intentionally part of the homelab topology.
2. **Pin Talos `iscsi-tools` namespace tests in upgrade runbooks**: Whenever upgrading Talos worker schematics past `v1.12.5` (`v1.13.x` / `v1.14.x`), verify `talosctl get extensions | grep -i iscsi` and test a canary iSCSI PVC attach/detach so namespace path changes (`exit 127`) are caught before rolling stateful workloads.
3. **Track native Talos `LVMVolumeGroupConfig` (`siderolabs/talos#12578`)**: Re-evaluate removing privileged `lvmd` bootstrap DaemonSets once Sidero adds declarative disk-selector guardrails for LVM alongside `UserVolumeConfig`.

## 5. Related Catalog Articles

- [DRBD 9 Mainline Linux `7.5` (`for-next`, Dec 2026) and Talos LINSTOR Kernel-Module Elimination](./drbd-9-mainline-linux-75-for-next-dec-2026-and-talos-linstor-kmod-elimination-2026.md)
- [DRBD `9.35`, LINSTOR Quorum Split-Brain, and NVMe/TCP Benchmarks](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)
- [Cozystack `1.7` to `1.8`: `blockstor-go`, LINSTOR, `talm`, Talos `1.14`, DRBD/ZFS Gotchas, and CNCF Incubation](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)
- [CloudNativePG `1.30` with `pgvector` and LINSTOR on Talos Homelab](./cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md)
- [CockroachDB `26.2` LTS / `26.4` GA and Spanner Omni (2026 Refresh)](./cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh.md)
- [Citus `13` to `15.0` (2025–2026): PG17–PG19, MX-Safe Restore Points, Sorted-Merge Repack, and vs. CockroachDB/Spanner/Multigres for `fleet` and `super`](./citus-13-to-150-2025-2026-pg17-pg19-mx-safe-restore-points-sorted-merge-repack-security-hardening-and-vs-cockroachdb-spanner-multigres-for-fleet-and-super-2026.md)

## 6. Primary Sources

- `topolvm/topolvm` — Repository, CSI `1.5.0` & Kubernetes `1.34`–`1.36` matrix, and `v0.43.0` / `topolvm-chart-v17.4.0` releases (Nov 30 / Dec 1, 2026) — [github.com/topolvm/topolvm](https://github.com/topolvm/topolvm) and [Releases](https://github.com/topolvm/topolvm/releases)
- `siderolabs/talos` Discussion `#12578` — Native LVM support, `siderolabs/lvm2` extension gap, and Rook/Ceph disk-collision safety — [github.com/siderolabs/talos/discussions/12578](https://github.com/siderolabs/talos/discussions/12578)
- OneUptime (Mar 3 / May 16, 2026) & TrueCharts — TopoLVM on Talos Linux deployment (`lvmd`, `/run/topolvm` `extraMounts`, `CSIStorageCapacity`, thin pools) — [oneuptime.com TopoLVM on Talos](https://oneuptime.com/blog/post/2026-03-03-set-up-topolvm-on-talos-linux/view) and [truecharts.org TopoLVM guide](https://truecharts.org/guides/clustertool/csi/topolvm/)
- `democratic-csi/democratic-csi` & wazaari.dev (Sep 29, 2025) — API-only TrueNAS NFS/iSCSI on Talos Linux with `siderolabs/iscsi-tools` — [github.com/democratic-csi/democratic-csi](https://github.com/democratic-csi/democratic-csi) and [wazaari.dev/blog/truenas-talos-democratic-csi](https://wazaari.dev/blog/truenas-talos-democratic-csi)
- TrueNAS Forums (Jul 20, 2026) — *Enabling iSCSI Block Storage on `truenas-csi` + Talos `v1.13.6` + TrueNAS Goldeye (`25.10`)* (post-`v1.12.5` `iscsid` mount-namespace isolation & `ISCSIADM_HOST_STRATEGY` vs. `postStart` wrapper) — [forums.truenas.com topic 67018](https://forums.truenas.com/t/enabling-iscsi-block-storage-on-truenas-csi-talos-v1-13-6-truenas-goldeye/67018)
