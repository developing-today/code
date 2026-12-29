# LINSTOR Consistency Groups, `maxConcurrentEvacuations` & NRI Volume QoS Guardrails on Talos

- **Slug**: `linstor-consistency-groups-and-evacuation-guardrails-for-talos-starter`
- **Category**: Kubernetes Block Storage & Homelab Operations
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [LINSTOR 1.35.2, DRBD 9.3.4 / 9.2.20 & Piraeus Operator 2.11 (Late 2026 Refresh)](./linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026.md)
  - [DRBD 9.2, LINSTOR & Piraeus Operator (2026 Refresh)](./drbd-92-linstor-and-piraeus-operator-2026-refresh.md)
  - [Piraeus 2.11 NRI Volume QoS & DRBD 9.3.5 on Talos 1.15 Homelab Starter](./piraeus-211-nri-volume-qos-and-drbd-935-on-talos-115-homelab-starter.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Across **Piraeus Operator `v2.11.0`** (August 4, 2026), **`v2.12.0`** (September 17, 2026), and **`v2.12.1`** (October 28, 2026 — shipping **LINSTOR `1.35.3`**, **LINSTOR CSI `1.13.2`**, **DRBD `9.3.4`**, and **`kTLS-utils 1.5.0`**), Piraeus Datastore closed three major operational gaps for multi-volume Kubernetes clusters: (1) **CSI Consistency Groups** (`linstor.csi.linbit.com/consistency-group`) that co-locate multiple PVCs as volumes of one shared LINSTOR/DRBD resource for crash-consistent failover and atomic `VolumeGroupSnapshot` backups, (2) **`LinstorCluster.spec.maxConcurrentEvacuations`** to serialize Satellite node drains, and (3) **per-volume cgroupv2 `io.max` QoS** enforced via the `nri-volume-qos` Node Resource Interface plugin ([Piraeus Releases](https://github.com/piraeusdatastore/piraeus-operator/releases), [Use Consistency Groups](https://piraeus.io/docs/v2.11.0/how-to/consistency-groups/), [Configure Volume IO Limits](https://piraeus.io/docs/v2.12.1/how-to/volume-qos/)).

## 2. Architecture & Component Stack (v2.11.0 → v2.12.1)

| Piraeus Release | Release Date | LINSTOR  | LINSTOR CSI | DRBD    | Key Guardrail / Hardening Changes                                                                                                       |
| --------------- | ------------ | -------- | ----------- | ------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| **`v2.10.7`**   | 2026-05-13   | `1.33.3` | `1.11.2`    | `9.3.2` | Fixed node evacuation hang loop introduced in LINSTOR 1.33+; added status cache                                                         |
| **`v2.10.8`**   | 2026-07-09   | `1.33.3` | `1.11.3`    | `9.3.3` | Minimum version for Volume QoS CSI metadata; fixed HA Controller snapshot-triggered failover                                            |
| **`v2.11.0`**   | 2026-08-04   | `1.34.2` | `1.12.0`    | `9.3.3` | Added `maxConcurrentEvacuations`, CSI Consistency Groups, NRI Volume QoS docs                                                           |
| **`v2.12.0`**   | 2026-09-17   | `1.35.2` | `1.13.1`    | `9.3.4` | Min K8s `v1.30`, `fsGroupPolicy: File` (RWX), auto TLS cert rotation, removed cluster-wide Secrets RBAC                                 |
| **`v2.12.1`**   | 2026-10-28   | `1.35.3` | `1.13.2`    | `9.3.4` | `kTLS-utils 1.5.0`, multi-node pod spread default, `drbd-reactor` metrics-hang auto-restart, `csi-provisioner v6.3.0` snapshot RBAC fix |

## 3. Mechanics, Protocols & State Models

### 3.1 Multi-PVC Crash Consistency (`linstor.csi.linbit.com/consistency-group`)

- **Problem**: By default, each PVC maps to an independent LINSTOR resource with its own DRBD replication stream. If a database separates data and WAL across two PVCs and one DRBD connection pauses or lags before a node crash, the failover node sees a torn state that never existed on the primary.
- **Mechanism**: Labeling PVCs in the same namespace with `linstor.csi.linbit.com/consistency-group: <group-name>` at **creation time** causes LINSTOR CSI to provision them as separate volume numbers (`VolumeNr 0, 1, ...`) inside a single shared resource (`cg-<uuid>`), sharing one DRBD replication connection, write-order sequence, and node placement ([Use Consistency Groups](https://piraeus.io/docs/v2.11.0/how-to/consistency-groups/)).
- **Group Snapshots & Restore**: Requires `external-snapshotter v8.6.0+` (`groupsnapshot.storage.k8s.io/v1`), `--feature-gates=CSIVolumeGroupSnapshot=true` on `snapshot-controller`, and a snapshot-capable pool (`LVM_THIN`, `FILE_THIN`, `ZFS`, or `ZFS_THIN`). A `VolumeGroupSnapshot` triggers one atomic LINSTOR snapshot (`groupsnapshot-<uuid>`) covering all member volumes. Restoring requires recreating **all** member PVCs together with a new consistency-group label, exact matching sizes, and each PVC referencing its generated `VolumeSnapshot` as `dataSource`.

### 3.2 Evacuation Throttling (`LinstorCluster.spec.maxConcurrentEvacuations`)

- Applies to both direct node removals and ClusterAPI-driven drains ([LINBIT Forum v2.11.0](https://forums.linbit.com/t/linstor-operator-2-11-0/1253), [Satellite Deletion Policies](https://piraeus.io/docs/v2.12.1/explanation/deletion-policies/)).
- When `maxConcurrentEvacuations: 1` is set, only one `LinstorSatellite` evacuates at a time; additional draining nodes queue with `SatelliteEvacuated` condition reason `Waiting` until the active evacuation completes and all resources/snapshots leave the node.

### 3.3 Per-Volume I/O QoS (`nri-volume-qos` + Linux cgroupv2 `io.max`)

- **Two-component path**: LINSTOR CSI stores `qos.linbit.com/{rbps,wbps,riops,wiops}` (plain integers or Kubernetes quantities such as `"40Mi"`, `"2000"`) as auxiliary properties on the LINSTOR resource definition and publishes them alongside `qos.linbit.com/device` (e.g., `/dev/drbd1000`) in `VolumeAttachment` metadata. The `nri-volume-qos` DaemonSet (`oci://ghcr.io/piraeusdatastore/nri-volume-qos`) intercepts container startup via NRI and writes Linux kernel `5.14+` cgroupv2 `io.max` rules for both filesystem and raw block volumes ([Configure Volume IO Limits](https://piraeus.io/docs/v2.12.1/how-to/volume-qos/)).
- **Runtime prerequisites**: Requires `containerd 1.7+` (`[plugins."io.containerd.nri.v1.nri"] disable = false`; enabled by default in `containerd 2.0+`) or `CRI-O 1.26+`, and kernel `5.14+` with cgroupv2 IO controller.
- **Live updates**: Modifying a `StorageClass` only affects newly provisioned PVCs; existing volumes are updated via `linstor resource-definition set-property --aux <pv-name> qos.linbit.com/wbps 10Mi` and take effect on the next pod detach/re-attach cycle.

## 4. Benchmarks & Verification Evidence

Primary-source `fio` verification from Piraeus Datastore `v2.12.1` documentation (`--rw=randrw --bs=128k --direct=1 --ioengine=libaio --iodepth=8 --runtime=30`, StorageClass limits `rbps: 40Mi`, `wbps: 20Mi`, `riops: 4000`, `wiops: 2000`) ([Configure Volume IO Limits](https://piraeus.io/docs/v2.12.1/how-to/volume-qos/)):

| Metric                   | Configured Limit              | Observed `fio` Result      | Delta    |
| ------------------------ | ----------------------------- | -------------------------- | -------- |
| Read Bandwidth (`rbps`)  | `40 MiB/s` (`41,943,040 B/s`) | `40.1 MiB/s` (`42.0 MB/s`) | `+0.25%` |
| Write Bandwidth (`wbps`) | `20 MiB/s` (`20,971,520 B/s`) | `20.0 MiB/s` (`21.0 MB/s`) | `0.0%`   |

## 5. Trade-Offs & Hard Operational Restrictions

- **Consistency Group restrictions**:
  - Label must exist at PVC creation time (retroactive labeling is a no-op); all members must share one namespace and one `StorageClass`.
  - No individual `VolumeSnapshot` on a group member; no cloning a group member from a standalone volume/snapshot; no restoring a member snapshot outside a full-group restore.
  - **RWX Filesystem (NFS) is incompatible** with consistency groups (though **RWX Block** for KubeVirt live migration IS supported).
  - Individual member deletion IS allowed; the shared LINSTOR resource is deleted with its last member.
- **Per-container QoS multiplication**: `nri-volume-qos` applies `io.max` **per container**, so two containers mounting the same PVC can each consume up to `100%` of the configured limit (`2×` aggregate).
- **Upgrade RBAC breaking change (`v2.12.0+`)**: Piraeus `v2.12.0` removed cluster-wide Secrets read permissions from both the Operator and CSI Controller; S3 snapshot backups will fail unless explicit RBAC grants access to the credentials Secret before upgrading ([Piraeus Releases](https://github.com/piraeusdatastore/piraeus-operator/releases)).
- **Kubernetes version floor**: `v2.12.0+` requires Kubernetes `>= v1.30`.

## 6. Cross-Platform, Talos Linux & Bare-Metal Implications

- **Talos Linux specifics**: Talos is immutable (no SSH, no host package manager), uses `containerd` (NRI enabled by default in `containerd 2.0+`; configurable via machine config `files` patch on `1.7.x`), and mounts `/var/lib/kubelet` cleanly for `nri-volume-qos` (unlike `k0s`/`MicroK8s` which require `hostPaths.kubeletPodsDir`). Because Talos uses a read-only rootfs and declarative machine upgrades, `maxConcurrentEvacuations: 1` prevents rolling Talos OS upgrades from saturating 10GbE/25GbE replication links across a 3-node Threadripper cluster.
- **No Wasm/Android runtime surface**: LINSTOR/DRBD/NRI are strictly Linux kernel + Kubernetes node-level storage primitives; Wasm/Android clients interact only indirectly via hosted APIs backed by these volumes.

## 7. Evidence Classification

### Verified Facts

- Piraeus Operator `v2.11.0` (Aug 4, 2026) introduced `LinstorCluster.spec.maxConcurrentEvacuations` and CSI consistency groups (`linstor.csi.linbit.com/consistency-group`); `v2.12.0` (Sep 17, 2026) upgraded to LINSTOR `1.35.2` / CSI `1.13.1` / DRBD `9.3.4`, raised min K8s to `v1.30`, added auto TLS cert rotation, and removed cluster-wide Secrets RBAC; `v2.12.1` (Oct 28, 2026) upgraded to LINSTOR `1.35.3` / CSI `1.13.2` / `kTLS-utils 1.5.0` ([Piraeus Releases](https://github.com/piraeusdatastore/piraeus-operator/releases)).
- Consistency groups require `external-snapshotter v8.6.0+` with `--feature-gates=CSIVolumeGroupSnapshot=true`, snapshot-capable pools (`LVM_THIN`/`FILE_THIN`/`ZFS`/`ZFS_THIN`), and disallow RWX Filesystem mode while permitting RWX Block mode ([Use Consistency Groups](https://piraeus.io/docs/v2.11.0/how-to/consistency-groups/)).
- `nri-volume-qos` enforces `qos.linbit.com/{rbps,wbps,riops,wiops}` per container via cgroupv2 `io.max` (kernel `5.14+`, `containerd 1.7+` / `CRI-O 1.26+`) and tracked `40.1 MiB/s` read / `20.0 MiB/s` write against `40Mi`/`20Mi` limits in `fio` ([Configure Volume IO Limits](https://piraeus.io/docs/v2.12.1/how-to/volume-qos/)).

### Vendor Claims

- LINBIT reports that WEDOS operates a production LINSTOR/DRBD cluster exceeding 500 nodes and highlights Red Hat OpenShift Virtualization certification ([LINBIT KubeCon NA 2026 Roundup](https://linbit.com/blog/meet-linbit-at-kubecon-north-america-2026-a-linstor-in-kubernetes-development-roundup/)).

### Speculation & Operational Hypotheses

- Setting `maxConcurrentEvacuations: 1` alongside tiered `StorageClass` QoS profiles (e.g., capping bulk CI/VM scratch pools at `200 MiB/s` while leaving database consistency-group classes uncapped) is expected to eliminate tail-latency spikes during Talos rolling upgrades on a 3-node Threadripper homelab, pending live cluster `fio` + drain validation.

## 8. Primary Citations

1. [Piraeus Operator Releases (`v2.10.7`–`v2.12.1`)](https://github.com/piraeusdatastore/piraeus-operator/releases) — Exact version matrix, RBAC tightening, TLS rotation, `maxConcurrentEvacuations`, and `v2.12.1` component pins.
2. [Piraeus Datastore: Use Consistency Groups](https://piraeus.io/docs/v2.11.0/how-to/consistency-groups/) — `linstor.csi.linbit.com/consistency-group`, `cg-<uuid>`, `VolumeGroupSnapshot`, full-group restore, and restrictions.
3. [Piraeus Datastore: Configure Volume IO Limits (QoS)](https://piraeus.io/docs/v2.12.1/how-to/volume-qos/) — `nri-volume-qos`, `qos.linbit.com/*`, cgroupv2 `io.max`, `fio` verification, and `--aux` live updates.
4. [Piraeus Datastore: Satellite Deletion Policies](https://piraeus.io/docs/v2.12.1/explanation/deletion-policies/) — `LinstorCluster.spec.maxConcurrentEvacuations` and `SatelliteEvacuated: Waiting` semantics.
5. [LINBIT Community: LINSTOR Operator 2.11.0 Announcement](https://forums.linbit.com/t/linstor-operator-2-11-0/1253) — Release notes for `2.11.0` consistency groups, evacuation throttling, and NRI QoS.
6. [LINBIT Blog: KubeCon NA 2026 LINSTOR in Kubernetes Roundup](https://linbit.com/blog/meet-linbit-at-kubecon-north-america-2026-a-linstor-in-kubernetes-development-roundup/) — Sequential write ordering across consistency-group volumes and 500-node WEDOS scale note.

## Supplemental: Relevance to `developing-today/code`

- **Fleet (Talos Threadripper Homelab & K8s Storage)**: Target **Piraeus Operator `v2.12.1`** (rather than `v2.11.0`) on Talos so clusters gain `LINSTOR 1.35.3` / `CSI 1.13.2` / `DRBD 9.3.4`, automatic Satellite/Controller TLS rotation, and `drbd-reactor` auto-restart—while explicitly granting S3 backup Secret RBAC before upgrading. Pin `LinstorCluster.spec.maxConcurrentEvacuations: 1`, label multi-PVC database deployments (separate data + WAL) with `linstor.csi.linbit.com/consistency-group`, enable `--feature-gates=CSIVolumeGroupSnapshot=true` on `snapshot-controller`, and deploy `nri-volume-qos` to isolate noisy KubeVirt/CI workloads from latency-sensitive Fleet services.
- **`id` & Super**: Self-hosted `id` storage nodes and Super workspace backends running on Fleet Kubernetes clusters get crash-consistent multi-volume failover (e.g., SQLite/Postgres WAL + blob index PVCs) and bounded noisy-neighbor disk I/O without sacrificing local NVMe performance.
- **Launchpad & Roc**: Build/CI runners for Launchpad Android and Roc Arcade artifacts running on Fleet can be placed in a QoS-capped `StorageClass` (`qos.linbit.com/wbps`, `qos.linbit.com/wiops`) so artifact-cache churn never starves production `id` or database volumes.
