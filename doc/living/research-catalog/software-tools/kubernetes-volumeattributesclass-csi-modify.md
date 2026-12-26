---
slug: kubernetes-volumeattributesclass-csi-modify
title: "Kubernetes VolumeAttributesClass (GA 1.34) & Online CSI ModifyVolume for LINSTOR/DRBD"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-06-26"
related_items:
  - kubernetes-134-to-137-dra-storage-admission-2026.md
  - piraeus-v2-linstor-drbd9-quorum-tiebreaker.md
  - ../databases-authz-infra/kubernetes-135-in-place-resize-and-gateway-api-migration-for-talos.md
---

# Kubernetes `VolumeAttributesClass` (GA 1.34) & Online CSI `ModifyVolume` for LINSTOR/DRBD

## 1. Executive Summary

Graduated to **Stable (GA) in Kubernetes 1.34** (August 27, 2025, `KEP-3751`), **`VolumeAttributesClass`** (`storage.k8s.io/v1`) introduces a Kubernetes-native, declarative API for modifying mutable volume attributes—such as provisioned IOPS, throughput, or storage tier—on **bound PersistentVolumeClaims (PVCs)** without recreating PVCs or restarting stateful pods ([Kubernetes v1.34 Release Blog](https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/), [KEP-3751](https://www.kubernetes.dev/resources/keps/3751/)).

However, adopting `VolumeAttributesClass` on bare-metal clusters running **Piraeus/LINSTOR/DRBD** or **Ceph-CSI** reveals a critical CSI specification boundary: Kubernetes invokes **`ControllerModifyVolume`** (`MODIFY_VOLUME` controller capability), whereas **no `NodeModifyVolume` RPC exists in the CSI spec** ([ceph/ceph-csi#4662](https://github.com/ceph/ceph-csi/issues/4662)). Control-plane-enforced cloud block stores (e.g., AWS EBS CSI) apply IOPS/throughput changes live, while node-enforced kernel cgroup QoS drivers (such as Ceph-CSI kernel RBD `io.max`) update metadata without updating running pods' cgroups until pod recreation—and `linstor-csi` (`v1.7+` / `linstor-server v1.35.1`) still requires verifying driver-level `ControllerModifyVolume` support vs. LINSTOR's native controller/resource-group modification path.

## 2. Architecture & Lifecycle (`KEP-3751`)

`VolumeAttributesClass` separates immutable provisioning topology (`StorageClass`) from mutable runtime performance or policy parameters (`VolumeAttributesClass`):

| Object / Component                                                   | Mutability & Role                                                         | Key Invariant                                                                                                               |
| :------------------------------------------------------------------- | :------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------------------------------------------- |
| `StorageClass`                                                       | Immutable provisioning class (driver, topology, filesystem)               | Conflicts between `StorageClass.parameters` and `VolumeAttributesClass.parameters` must return an error from the CSI driver |
| `VolumeAttributesClass`                                              | Cluster-scoped, immutable parameter map (`driverName` + `parameters`)     | Protected from premature deletion by `kubernetes.io/vac-protection` finalizer while referenced by any PVC or unbound PV     |
| `PVC.spec.volumeAttributesClassName`                                 | Mutable on **bound PVCs** (immutable until binding completes)             | Prevents quota races during initial provisioning; triggers CSI `ControllerModifyVolume` on change                           |
| `PVC.status.currentVolumeAttributesClassName` & `modifyVolumeStatus` | Controller-managed observed state (`Pending`, `InProgress`, `Infeasible`) | Reports transition progress and driver rejections without mutating the pod spec                                             |
| CSI `ControllerModifyVolume`                                         | Controller-side gRPC RPC gated by `MODIFY_VOLUME` capability              | Parameters are driver-interpreted; invalid parameters return `INVALID_ARGUMENT` and fall back to workable defaults          |

## 3. History & Evolution

1. **Alpha (`v1.29`) -> Beta (`v1.31`, Aug 2024)**: SIG Storage introduced `VolumeAttributesClass` under `KEP-3751` alongside `external-resizer` integration to replace ad-hoc vendor annotations and out-of-band CLI calls ([Kubernetes v1.31 Release Blog](https://kubernetes.io/blog/2024/08/13/kubernetes-v1-31-release/)).
2. **Stable / GA (`v1.34`, Aug 27, 2025)**: Graduated to `v1` alongside **Recovery from Volume Expansion Failure** (allowing users to cancel unsupported expansions and retry with smaller values) ([Kubernetes v1.34 Release Blog](https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/)).
3. **2025–2026 Driver Reality Check**: While `kubectl get pvc` now exposes the `VOLUMEATTRIBUTESCLASS` column by default across LINSTOR and Ceph clusters ([LINBIT LINSTOR CSI Blog, Apr 2026](https://linbit.com/blog/linstor-csi-plugin-for-kubernetes/)), bare-metal CSI drivers highlighted the missing `NodeModifyVolume` RPC for node-side kernel cgroup enforcement ([ceph/ceph-csi#4662](https://github.com/ceph/ceph-csi/issues/4662)).

## 4. CSI Driver Support Matrix & Mechanics

| CSI Driver                                                 | `ControllerModifyVolume` Status                                                                                                                                  | Live Enforcement Behavior                                                                                                                   | Bare-Metal / DRBD Implication                                                                                                                                                                     |
| :--------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **AWS EBS CSI** (cloud baseline)                           | Supported (IOPS, throughput, volume type)                                                                                                                        | Applied live on AWS control plane; zero pod restarts                                                                                        | Reference model for `KEP-3751` vertical scaling                                                                                                                                                   |
| **Ceph-CSI (`ceph/ceph-csi#4662`)**                        | Open enhancement; controller updates RBD image metadata                                                                                                          | Kernel RBD cgroup v2 `io.max` (written at `NodePublishVolume`) does **not** update live without `NodeModifyVolume`                          | Requires pod cycling for node-level cgroup QoS changes until CSI adds `NodeModifyVolume`                                                                                                          |
| **`linstor-csi` (`Piraeus v2` / `linstor-server 1.35.1`)** | `VOLUMEATTRIBUTESCLASS` column visible in K8s `1.34+` (`<unset>` by default); no documented live `ControllerModifyVolume` handler for DRBD replica-count changes | LINSTOR controller natively supports online DRBD resource-group / property changes (`DrbdOptions/*`, replica placement) via LINSTOR API/CLI | Do not assume patching `volumeAttributesClassName` on a `linstor-csi` PVC live-scales DRBD replicas; use LINSTOR resource-group/satellite policies until `linstor-csi` advertises `MODIFY_VOLUME` |

### 4.1 Failure, Conflict & Rollback Semantics

- **Pre-bind immutability**: A PVC's `volumeAttributesClassName` cannot be modified while `Pending`; the binding controller locks the initial class to prevent quota bypasses ([KEP-3751](https://www.kubernetes.dev/resources/keps/3751/)).
- **Conflict rejection**: If a `VolumeAttributesClass` specifies a key that contradicts `StorageClass.parameters`, the CSI driver must reject `ControllerModifyVolume` rather than silently overriding immutable storage topology.
- **Invalid arguments & partial transitions**: When `ControllerModifyVolume` returns `INVALID_ARGUMENT` or fails mid-transition, the PVC emits warning events and `currentVolumeAttributesClassName` remains at the last successfully applied class. Unlike cloud single-API calls, mutating multi-replica DRBD attributes (such as `auto-place` replica count or `c-max-rate` resync bandwidth) involves asynchronous satellite reconciliation and potential `SyncSource`/`SyncTarget` resyncs—meaning a naive synchronous CSI RPC risks timeouts or split parameter states across replicas.
- **Deletion protection**: The `vac_finalizer_controller` attaches `kubernetes.io/vac-protection` to any referenced `VolumeAttributesClass`. Deleting it marks it terminating until all referencing PVCs detach, and recreating a class with the same name fails until finalizers clear ([KEP-3751](https://www.kubernetes.dev/resources/keps/3751/)).

## 5. Benchmarks, Performance & Operational Overhead

- **API & sidecar overhead**: `VolumeAttributesClass` adds negligible API-server overhead (cluster-scoped CRD-like native object + informer watch in `external-resizer` / `external-provisioner`).
- **Storage-plane cost**: On LINSTOR/DRBD, changing replication factor (e.g., 2 -> 3 replicas) or storage tier triggers a full network resync across the DRBD replication NIC (bounded by 10/25 GbE link bandwidth and NVMe write endurance), whereas changing cgroup/DRBD QoS rate limits is near-instantaneous once propagated to the node.

## 6. Trade-Offs & Failure Modes

- **Silent no-op vs. explicit rejection**: If a CSI driver does not advertise `MODIFY_VOLUME`, patching `PVC.spec.volumeAttributesClassName` will not modify the backing volume and leaves the PVC in an unapplied state with controller events—operators must alert on `PVC.spec.volumeAttributesClassName != PVC.status.currentVolumeAttributesClassName`.
- **The `NodeModifyVolume` gap**: Any bare-metal QoS tier implemented via Linux `cgroup v2` `io.max` on the node cannot honor live `VolumeAttributesClass` transitions without either an out-of-band node daemon (such as a LINSTOR satellite) or a future CSI `NodeModifyVolume` RPC ([ceph/ceph-csi#4662](https://github.com/ceph/ceph-csi/issues/4662)).
- **Name-collision lockouts**: Deleting a `VolumeAttributesClass` that is still referenced by one forgotten PVC blocks reuse of that class name cluster-wide until the finalizer clears.

## 7. Cross-Platform, Wasm & Android Implications

- **Immutable OS nodes (`Talos Linux`)**: On Talos, all storage-plane mutations must flow through Kubernetes APIs (`VolumeAttributesClass`, `LinstorSatelliteConfiguration`) or LINSTOR controller APIs—never SSH/host scripts—making `ControllerModifyVolume` adoption in `linstor-csi` a high-value upstream watch item.
- **Client tiers (`Launchpad` / `Super` / Wasm)**: Client apps are insulated from PVC mechanics, but online volume QoS/tier scaling without pod restarts directly reduces tail-latency stalls and connection drops for backing `id` and `Super` stateful pods.

## 8. Evidence Classification

### Verified Facts

- `VolumeAttributesClass` graduated to Stable (GA) in Kubernetes `v1.34` (Aug 27, 2025) under `KEP-3751`, requiring CSI drivers to implement `ControllerModifyVolume` (`MODIFY_VOLUME`) ([Kubernetes v1.34 Release Blog](https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/), [KEP-3751](https://www.kubernetes.dev/resources/keps/3751/)).
- `KEP-3751` enforces pre-bind PVC immutability, `kubernetes.io/vac-protection` deletion finalizers, conflict errors between `StorageClass` and `VolumeAttributesClass`, and `INVALID_ARGUMENT` fallback behavior.
- In `ceph/ceph-csi#4662`, maintainers confirmed that `NodeModifyVolume` does not exist in the CSI specification, so kernel RBD cgroup v2 `io.max` limits written at `NodePublishVolume` require pod cycling to reflect `VolumeAttributesClass` updates ([ceph/ceph-csi#4662](https://github.com/ceph/ceph-csi/issues/4662)).
- LINBIT's April 2026 `linstor-csi` walkthrough shows Kubernetes `1.34+` PVCs reporting `VOLUMEATTRIBUTESCLASS` as `<unset>` by default, with `linstor-server` reaching `v1.35.1` in September 2026 ([LINBIT Blog](https://linbit.com/blog/linstor-csi-plugin-for-kubernetes/), [FAUN LINSTOR Overview](https://faun.dev/toolbox/amazon-elastic-block-store-ebs-vs-linstor/)).

### Vendor / Project Claims

- SIG Storage positions `VolumeAttributesClass` as the generic Kubernetes-native replacement for provider-specific out-of-band volume tuning APIs ([Kubernetes v1.34 Release Blog](https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/)).

### Speculation & Open Design Questions

- Whether `piraeusdatastore/linstor-csi` will implement `ControllerModifyVolume` for safe LINSTOR controller-propagated properties (like DRBD `c-max-rate` or storage-tier QoS) while explicitly rejecting unsafe live replica-count downgrades remains an open upstream design question; `Fleet` clusters should verify `CSIDriver` / `ControllerGetCapabilities` output after each `piraeus-operator` upgrade before enabling `VolumeAttributesClass` in production manifests.

## 9. Primary Citations

1. [Kubernetes v1.34 Release Blog — `VolumeAttributesClass` Stable (Aug 27, 2025)](https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/)
2. [KEP-3751: Kubernetes `VolumeAttributesClass` and `ModifyVolume`](https://www.kubernetes.dev/resources/keps/3751/)
3. [Kubernetes v1.31 Release Blog — `VolumeAttributesClass` Beta (Aug 13, 2024)](https://kubernetes.io/blog/2024/08/13/kubernetes-v1-31-release/)
4. [ceph/ceph-csi Issue #4662 — `ModifyVolume` & Missing CSI `NodeModifyVolume` for Kernel RBD cgroup QoS](https://github.com/ceph/ceph-csi/issues/4662)
5. [LINBIT Blog — Integrating External LINSTOR Clusters With Kubernetes (Apr 10, 2026)](https://linbit.com/blog/linstor-csi-plugin-for-kubernetes/)
6. [FAUN — Amazon EBS vs. LINSTOR (`linstor-server v1.35.1`, Sep 2026)](https://faun.dev/toolbox/amazon-elastic-block-store-ebs-vs-linstor/)

## 10. Concrete Relevance to `developing-today/code`

- **`Fleet` (Talos + Piraeus/LINSTOR/DRBD)**: Track `linstor-csi` `ControllerGetCapabilities` for `MODIFY_VOLUME` on each `piraeus-operator` upgrade, but keep DRBD replica counts and resync-rate tuning managed declaratively via LINSTOR `StorageClass` / resource-group policies until `linstor-csi` officially ships `ControllerModifyVolume`. Add a Prometheus alert for any PVC where `spec.volumeAttributesClassName` diverges from `status.currentVolumeAttributesClassName`.
- **`id` & `Super` Stateful Storage**: Pair `Kubernetes 1.35+` In-Place Pod Resize (for CPU/RAM) with `VolumeAttributesClass` (once supported by the backing CSI driver) so stateful `id-store` / `redb` / PostgreSQL pods can vertically scale both compute and I/O without dropping live QUIC/WebSocket connections.
- **`Launchpad` & Roc**: Indirect operational benefit—zero-restart storage and compute scaling on `Fleet` reduces reconnect storms for mobile `Launchpad` clients and long-lived ROC Arcade lobbies.
