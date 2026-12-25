# LINSTOR 1.35.2, DRBD 9.3.4 / 9.2.20 & Piraeus Operator 2.11 (Late 2026 Refresh)

- **Slug**: `linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026`
- **Category**: Software-Defined Block Storage, DRBD & Kubernetes CSI
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [LINSTOR Consistency Groups & Max-Concurrent-Evacuation Guardrails for Talos Starter](./linstor-consistency-groups-and-evacuation-guardrails-for-talos-starter.md)
  - [DRBD 9.2, LINSTOR & Piraeus Operator (2026 Refresh)](./drbd-92-linstor-and-piraeus-operator-2026-refresh.md)
  - [Piraeus 2.11 NRI Volume QoS & DRBD 9.3.5 on Talos 1.15 Homelab Starter](./piraeus-211-nri-volume-qos-and-drbd-935-on-talos-115-homelab-starter.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

By late **2026**, the **LINBIT / Piraeus Datastore** Kubernetes stack converged on **Piraeus Operator `2.11`**, **LINSTOR `1.35.2`**, **LINSTOR CSI `1.13.1`**, and **DRBD `9.3.4`** (paired with `drbd-9.2.20` on the 9.2 branch, released September 2026) ([Piraeus Operator Releases](https://github.com/piraeusdatastore/piraeus-operator/releases), [LINBIT Blog](https://linbit.com/blog/), [Insight into the Latest DRBD Release](https://linbit.com/blog/insight-into-the-latest-drbd-release/)). Major operational milestones include **LINSTOR CSI consistency groups** (co-locating related PVCs as volumes of a single LINSTOR resource for crash-consistent multi-volume failover), **per-volume I/O QoS limits** (shipped in Operator `2.11.0` + CSI `1.11.3+`), **`maxConcurrentEvacuations`** throttling, `fsGroupPolicy: File` for RWX filesystem volumes, and **Red Hat OpenShift Virtualization certification** (August 11, 2026).

## 2. Key 2026 Stack Changes & Reliability Fixes

| Component / Feature                | What Changed in 2026                                                                                                                                                                                                                                                                                            | Operational Impact                                                                                                               |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| **LINSTOR CSI Consistency Groups** | PVCs sharing `linstor.csi.linbit.com/consistency-group` are provisioned as separate volumes of one LINSTOR resource ([Piraeus Releases](https://github.com/piraeusdatastore/piraeus-operator/releases))                                                                                                         | Guarantees a failover node sees a crash-consistent view across multi-PVC workloads (e.g., DB data + WAL volumes)                 |
| **Per-Volume I/O QoS**             | Operator `2.11.0` + LINSTOR CSI `1.11.3+` expose per-volume IOPS/bandwidth QoS limits ([LINBIT Blog](https://linbit.com/blog/))                                                                                                                                                                                 | Prevents noisy-neighbor pods or VM disks from saturating shared NVMe/ZFS pools                                                   |
| **Evacuation & Pool Hygiene**      | `LinstorCluster.spec.maxConcurrentEvacuations`; custom `lvcreate`/`zpool create` args; pools register only after backing VG/ZFS pool & source devices exist; fixed node-evacuation regression introduced in LINSTOR `1.33+` ([Piraeus Releases](https://github.com/piraeusdatastore/piraeus-operator/releases)) | Eliminates evacuation storms during cluster maintenance and prevents stuck error-state storage pools                             |
| **RWX & Pod Spread**               | Minimum K8s raised to **`v1.30`**; `fsGroupPolicy: File` applied to RWX filesystem PVCs; default pod anti-affinity/spread across nodes; fixed HA Controller bug that could spuriously trigger failover during snapshots ([Piraeus Releases](https://github.com/piraeusdatastore/piraeus-operator/releases))     | Safer RWX permissions, faster controller failover, and fewer false-positive HA failovers during S3 incremental snapshots         |
| **Ecosystem & OS Support**         | Red Hat Certified for **OpenShift Virtualization** (Aug 11, 2026); Ubuntu 26.04 DRBD module loader; documented host kernel modules when DRBD Module Loader is disabled ([LINBIT Blog](https://linbit.com/blog/), [Piraeus Releases](https://github.com/piraeusdatastore/piraeus-operator/releases))             | Cleaner support for immutable OS nodes (Talos) where DRBD kernel modules come from system extensions rather than runtime loaders |

## 3. Trade-Offs & Failure Modes

- **Kubernetes Version Floor**: Piraeus `2.11+` requires **Kubernetes `>= v1.30`**; older clusters must upgrade control planes before adopting `LINSTOR 1.35.2` / `CSI 1.13.1`.
- **Immutable Host Module Loading**: On Talos Linux, the runtime DRBD Module Loader is disabled—operators must match the Talos Image Factory DRBD system extension version cleanly against the host kernel and document required host modules per the updated Piraeus guidance.
- **Snapshot vs. HA Controller Interactions**: Historically, taking snapshots could race with the HA Controller and cause accidental failover; upgrading to HA Controller `>= 1.3.3` and CSI `>= 1.13.1` is mandatory if using automated S3 incremental snapshots.

## 4. Concrete Relevance to `developing-today/code` (Threadripper Homelab & Talos)

- **Multi-Volume StatefulSets on Talos**: Use `linstor.csi.linbit.com/consistency-group` for any homelab PostgreSQL/CloudNativePG or KubeVirt workloads splitting data and WAL/secondary disks so failover preserves cross-volume consistency.
- **Safe Node Maintenance**: Set `LinstorCluster.spec.maxConcurrentEvacuations: 1` on a 3-node Threadripper Talos cluster so draining a node never triggers simultaneous multi-node replication storms.

## 5. Verification & Epistemic Notes

- **Verified Facts**: Piraeus Operator `2.11` component matrix (`LINSTOR 1.35.2`, `LINSTOR CSI 1.13.1`, `DRBD 9.3.4`, `HA Controller 1.3.3`, `Affinity Controller 1.4.2`), K8s `v1.30` minimum, `linstor.csi.linbit.com/consistency-group`, `maxConcurrentEvacuations`, `fsGroupPolicy: File`, LINSTOR `1.33+` evacuation fix, snapshot HA failover fix, Ubuntu 26.04 loader, `drbd-9.2.20`/`9.3.4` (Sep 2026), per-volume QoS (Aug 17, 2026), and Red Hat OpenShift Virtualization certification (Aug 11, 2026) are verified directly from GitHub (`piraeusdatastore/piraeus-operator`) and `linbit.com`.
