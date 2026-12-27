---
slug: k8s-1-36-dra-in-place-resize-pod-certs-fleet
title: "Adopting Kubernetes 1.35–1.36 (DRA, In-Place Resize, PodCertificateRequest & VolumeGroupSnapshot) on fleet"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-01"
related_items:
  - kubernetes-1-34-to-1-36-dra-in-place-resize-pod-certs-volume-groups-2026.md
  - talos-linux-drbd-linstor-blockstor-cozystack-2026.md
---

# Adopting `Kubernetes 1.35`–`1.36` (`DRA`, In-Place Resize, `PodCertificateRequest` & `VolumeGroupSnapshot`) on `fleet`

## Executive Summary

Between `Kubernetes v1.34` (Aug 2025), `v1.35` ("Timbernetes", Dec 17, 2025), and `v1.36` ("Haru", Apr 22, 2026), upstream Kubernetes graduated four operational primitives that directly reshape stateful and GPU/accelerator workloads on **`fleet`** and homelab clusters: **Dynamic Resource Allocation (`DRA`)** (`resource.k8s.io/v1` GA in `v1.34`), **In-Place Pod Resource Resize** (GA in `v1.35`, KEP #1287), **`PodCertificateRequest` + `ClusterTrustBundle`** (Beta in `v1.35`, KEP #4317, deepened through `v1.37`), and **`VolumeGroupSnapshot`** (GA in `v1.36`, KEP #3476). At the same time, `v1.35`–`v1.36` introduced hard runtime cliffs — **complete removal of `cgroup v1` support in `v1.35`**, **`v1.35` being the final release supporting `containerd v1.x`** (requiring `containerd 2.0+` before `v1.36`), **`ipvs` kube-proxy deprecation in favor of `nftables`**, and **`gitRepo` volume removal**.

For `fleet`, the upgrade path is a two-phase sequence: (1) enforce node-runtime hygiene (`cgroup v2`, `containerd 2.0+`, `nftables`/Cilium eBPF, and `snapshot-controller >= 8.4.0` with `v1beta2`+/GA CRDs) before stepping to `v1.36`, and (2) adopt **In-Place Resize + `VolumeGroupSnapshot`** on stateful DB pods (PostgreSQL/CockroachDB/LINSTOR CSI) and **`PodCertificateRequest`** for short-lived mTLS workload identities.

## Release Progression & Mechanics (`v1.34` → `v1.36`)

### 1. Dynamic Resource Allocation (`DRA`, GA `v1.34`, KEP #4381)

- **Mechanism**: Replaces opaque integer `DevicePlugin` counters with structured `ResourceClaim`, `ResourceClaimTemplate`, `DeviceClass`, and `ResourceSlice` objects under `resource.k8s.io/v1`.
- **State Model**: Drivers advertise fine-grained hardware attributes (VRAM, PCIe topology, MIG profiles, NIC SR-IOV functions) via `ResourceSlice`; the scheduler evaluates CEL selectors at bind time and passes structured configuration parameters to the CSI-style kubelet DRA plugin.
- **Fleet Benefit**: Enables sharing homelab/edge GPUs, capture cards, or NVMe namespaces cleanly across AI inference and media jobs without maintaining fragile custom device-plugin daemons.

### 2. In-Place Pod Resource Resize (GA `v1.35`, KEP #1287)

- **Mechanism**: Mutates container `resources.requests` and `resources.limits` via the dedicated `pods/resize` subresource without recreating the pod or severing active TCP/QUIC connections.
- **Resize Policies & Constraints**:
  - Each container declares `resizePolicy` (`NotRequired` vs `RestartContainer`) independently for `cpu` and `memory`.
  - Memory decreases are **best-effort** and can be rejected/deferred if current RSS exceeds the new limit; deferred resizes are prioritized when node capacity frees up.
  - `status.containerStatuses[].allocatedResources` and `status.resize` (`Proposed`, `InProgress`, `Deferred`, `Infeasible`) expose the exact state machine to autoscalers (VPA) and GitOps controllers.

### 3. `PodCertificateRequest` & `ClusterTrustBundle` (Beta `v1.35`, KEP #4317)

- **Mechanism**: Eliminates static long-lived secrets and bearer-token bootstrapping for mTLS. When a pod mounts a `podCertificate` projected volume, **kubelet** generates a private key locally, submits a `PodCertificateRequest` bound to the pod UID/ServiceAccount, and relies on kube-apiserver **NodeRestriction** admission to prove the pod actually runs on that node. A signer controller populates `status.certificateChain`, and kubelet transparently rotates the key/cert before expiry while publishing trust roots via `ClusterTrustBundle`.
- **Security Payoff**: Private keys never leave the node filesystem/tmpfs, and workloads no longer need broad `cert-manager` CSI or sidecar agents just to obtain short-lived X.509 mTLS identities.

### 4. `VolumeGroupSnapshot` (GA `v1.36`, KEP #3476)

- **Mechanism**: Groups multiple `PersistentVolumeClaim` objects (e.g., WAL volume + primary data volume + index volume) via label selectors under a single `VolumeGroupSnapshot` so the CSI driver takes a **crash-consistent atomic point-in-time snapshot** across all member volumes simultaneously.
- **Operational Companion**: Pairs with [Talos Linux + DRBD/LINSTOR storage](talos-linux-drbd-linstor-blockstor-cozystack-2026.md) for multi-PVC stateful sets where independent per-PVC snapshots risk torn WAL/data recovery.

## Breaking Changes & Upgrade Pre-Flight Matrix

| Release           | Change / Removal                                                                                         | Impact on `fleet`                                            | Mandatory Pre-Flight Verification                                                                          |
| :---------------- | :------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------- |
| `v1.35`           | **`cgroup v1` support removed** (KEP #5573)                                                              | `kubelet` refuses to start on any `cgroup v1` node           | Verify `stat -fc %T /sys/fs/cgroup` returns `cgroup2fs` across all NixOS/Talos nodes                       |
| `v1.35` → `v1.36` | **`containerd v1.x` end-of-support** (`v1.35` is last release)                                           | `v1.36` requires `containerd 2.0+`                           | Check `kubelet_cri_losing_support` metric == `0` and upgrade all nodes to `containerd 2.0+` before `v1.36` |
| `v1.36`           | **`ipvs` kube-proxy mode deprecated** for `nftables`                                                     | Future removal path; stale `ipvs` rules drift                | Confirm Cilium eBPF kube-proxy replacement or migrate kube-proxy to `nftables`                             |
| `v1.36`           | **`gitRepo` volume removed**; `Fine-Grained Kubelet AuthZ` GA (KEP #2862); `SELinuxMount` GA (KEP #1710) | Legacy `gitRepo` pods fail admission; kubelet RBAC tightens  | Audit manifests for `gitRepo`, verify monitoring scrapers have fine-grained kubelet RBAC                   |
| `v1.36` CSI       | **`VolumeGroupSnapshot` CRD version skew**                                                               | Stale `v1beta1` CRDs can stall `VolumeSnapshot` `ReadyToUse` | Upgrade external `snapshot-controller >= 8.4.0` and CRDs (`v1beta2`+/GA) before upgrading CSI drivers      |

## Failure Modes & Operational Pitfalls

1. **CSI `VolumeGroupSnapshot` CRD Skew Bug**: Production CSI release notes (documented in NetApp Trident release notes) show that upgrading `csi-snapshotter` while leaving older `VolumeGroupSnapshots v1beta1` CRDs installed prevents even regular `VolumeSnapshots` from reaching `ReadyToUse` until `snapshot-controller >= 8.4.0` and updated CRDs are applied. Always upgrade CRDs and `snapshot-controller` in lockstep before bumping CSI drivers on `fleet`.
2. **In-Place Memory Shrink OOM / Deferral Loops**: Setting aggressive VPA downward memory resizes on JVM/Rust/Postgres workloads with large page caches causes `Deferred` or OOM-adjacent thrashing. Start with **CPU-only `NotRequired` in-place resizes** and **memory scale-up only**, gating memory scale-down behind explicit maintenance windows.
3. **Kubelet AuthZ Tightening (KEP #2862)**: Fine-grained kubelet API authorization in `v1.36` can break legacy Prometheus/VictoriaMetrics node scrapers or custom debug agents that relied on coarse `nodes/proxy` permissions.
4. **Image Pull Credential Policy (KEP #2535 & #4412)**: `v1.35` `imagePullCredentialsVerificationPolicy` and `v1.34` projected SA tokens for image pulls prevent pods from reusing cached private images pulled by another tenant without valid credentials — audit multi-tenant namespaces in `fleet` to ensure every namespace explicitly binds pull credentials.

## Verified Facts vs Vendor Claims vs Speculation

- **Verified Facts**:
  - `Kubernetes v1.35` ("Timbernetes", Dec 17, 2025) graduated In-Place Pod Resource Resize (KEP #1287) and `PreferSameNode`/`PreferSameZone` (KEP #3015) to GA, moved `PodCertificateRequest` (KEP #4317) to Beta, removed `cgroup v1` support (KEP #5573), and marked `v1.35` as the last release supporting `containerd v1.x` (tracked via `kubelet_cri_losing_support`).
  - `Kubernetes v1.36` ("Haru", Apr 22, 2026) graduated `VolumeGroupSnapshot` (KEP #3476), Fine-Grained Kubelet API AuthZ (KEP #2862), and `SELinuxMount` (KEP #1710) to GA, deprecated `ipvs` in favor of `nftables`, and removed `gitRepo` volumes.
  - The Kubernetes `v1.37` deep dive (Aug 28, 2026) confirms the kubelet-driven `PodCertificateRequest` + `ClusterTrustBundle` flow with signer controllers populating `status.certificateChain`.
  - NetApp Trident release notes document the real-world `csi-snapshotter` CRD mismatch bug where stale `VolumeGroupSnapshots v1beta1` CRDs block `VolumeSnapshots` from reaching `ReadyToUse` until `v1beta2`+ / `snapshot-controller >= 8.4.0`.
- **Vendor / Community Claims**:
  - Upstream Kubernetes release blogs position `In-Place Pod Resize` as eliminating restart-induced downtime for stateful databases and JVM/Go services during vertical scaling.
- **Speculation & Open Verification for `fleet`**:
  - Specific LINSTOR CSI driver release compatibility with `VolumeGroupSnapshot` GA (`v1`) on `fleet`'s exact Talos/NixOS kernel versions should be validated in a staging namespace before enabling automated production group snapshots.

## Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`Fleet`**: Direct upgrade runbook for cluster nodes (`cgroup v2` + `containerd 2.0+` + `nftables`/Cilium + `snapshot-controller >= 8.4.0`), unlocking zero-restart CPU scaling for stateful services and atomic multi-PVC backups.
- **`id` & `Super`**: `PodCertificateRequest` provides native, short-lived mTLS identities for internal `id` relay/control-plane pods and `Super` services without managing static TLS secrets; `PreferSameNode`/`PreferSameZone` (GA `v1.35`) keeps intra-node RPC latency low.
- **`Launchpad` & `Roc`**: `DRA` (`resource.k8s.io/v1`) enables deterministic scheduling of GPU/accelerator build or inference workers in `Launchpad` CI pipelines without custom device-plugin hacks.

## Primary Citations

- [Kubernetes Blog — `Kubernetes v1.35: Timbernetes` Release Notes (Dec 17, 2025)](https://kubernetes.io/blog/2025/12/17/kubernetes-v1-35-release/)
- [Kubernetes Blog — `Kubernetes v1.36: Haru` Release Notes (Apr 22, 2026)](https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/)
- [Kubernetes Blog — `Kubernetes v1.37`: Pod Certificates and Cluster Trust Bundles Deep Dive (Aug 28, 2026)](https://kubernetes.io/blog/2026/08/28/kubernetes-v1-37-pod-certificates-and-cluster-trust-bundles/)
- [NetApp Trident Release Notes — `csi-snapshotter` / `VolumeGroupSnapshot` CRD Compatibility Advisory](https://docs.netapp.com/us-en/trident/trident-rn.html)
- [Companion Catalog Article — `Kubernetes 1.34` to `1.36` Overview](./kubernetes-1-34-to-1-36-dra-in-place-resize-pod-certs-volume-groups-2026.md)
- [Companion Catalog Article — Talos Linux, DRBD/LINSTOR & Cozystack](./talos-linux-drbd-linstor-blockstor-cozystack-2026.md)
