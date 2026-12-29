# Kubernetes 1.37 `PodGroup` DRA Claims & Kueue for `fleet` GPU Workloads

- **Slug**: `k8s-137-podgroup-dra-claims-and-kueue-for-fleet-gpu-starter`
- **Category**: Kubernetes GPU Scheduling & Multi-Tenant Queuing
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (promoted from `r1` starter draft — primary-source grounded migration, DRA claim-splitting, and Kueue architecture for `fleet`)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Related Items**:
  - [Kubernetes v1.37 Workload / `PodGroup` (`v1beta1`), DRA Workload `ResourceClaims` (KEP-5729) & Kueue Gang Scheduling (2026)](./kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026.md)
  - [Kubernetes 1.36 DRA Partitionable GPUs & Device Taints on Talos Starter](./kubernetes-136-dra-partitionable-gpus-and-device-taints-on-talos-starter.md)
  - [Adopting `Kubernetes 1.35`–`1.36` (`DRA`, In-Place Resize, `PodCertificateRequest` & `VolumeGroupSnapshot`) on `fleet`](../software-tools/k8s-1-36-dra-in-place-resize-pod-certs-fleet.md)
- **Tracking**: `Refs #20785`

## Executive Summary

**Kubernetes v1.37** ("Garhwal", Aug 26, 2026; workload scheduling deep dive Sep 8, 2026) graduated two foundational GPU-scheduling primitives to **Beta**: native **Workload / `PodGroup` gang scheduling (`scheduling.k8s.io/v1beta1`, KEP-4671)** and **DRA Workload `ResourceClaims` (`DRAWorkloadResourceClaims`, KEP-5729)**. On `fleet`, this establishes a clean two-layer control plane for multi-node AI inference, distributed training, and batch GPU jobs: **Kueue (`1.1+` / `1.2+`)** acts as the multi-tenant admission, quota-borrowing, and fair-share queuing front-door (`ResourceFlavor`, `ClusterQueue`, `LocalQueue`), while **`kube-scheduler`** owns atomic gang placement, native `PodGroup` queueing, single-pass workload-aware preemption (`disruptionMode: {all: {}}`), and shared `PodGroup`-level DRA `ResourceClaim` allocation beyond the legacy 256-Pod `status.reservedFor` ceiling.

## Architecture & State Model (`v1.36` Alpha → `v1.37` Beta)

### 1. Native `Workload` & `PodGroup` Gang Scheduling (KEP-4671, `v1beta1`)

- **Object Separation**: `Workload` serves as the static template while `PodGroup` represents the live runtime scheduling unit (`spec.schedulingGroup.podGroupName` on member Pods).
- **Native `PodGroup` Queueing**: In `v1.36`, member Pods were queued individually inside `kube-scheduler`; in `v1.37`, only the top-level `PodGroup` enters the scheduling queue, eliminating queue fragmentation and enabling consistent group-level backoff.
- **Elastic Gang Sizing**: `minCount` became **mutable** in `v1.37`, letting controllers expand or gracefully shrink gang minimums on the fly without evicting already-scheduled Pods.
- **Unified Single-Pass Preemption**: The separate `WorkloadAwarePreemption` gate merged into `GenericWorkload`. `kube-scheduler` now runs the scheduling algorithm **once** during preemption simulation (assuming preemptor Pods) before reprieving victims, and default single-Pod preemption now respects `PodGroup` `disruptionMode: {all: {}}` so single high-priority Pods cannot silently break an atomic gang.

### 2. Shared DRA `ResourceClaims` for `PodGroups` (KEP-5729)

- **Shared Claim Lifecycle**: Referencing a `ResourceClaimTemplate` in `PodGroup.spec.resourceClaims` causes `kube-controller-manager` to generate a single `ResourceClaim` owned by the `PodGroup` and shared across all member Pods.
- **Exact-Match Binding Contract**: A member Pod binds to the shared `PodGroup` claim only when `name`, `resourceClaimName`, and `resourceClaimTemplateName` in `pod.spec.resourceClaims` **exact-match** the `PodGroup` declaration; otherwise `kube-scheduler` allocates an independent per-Pod claim.
- **Scale Beyond 256 Pods**: Storing the reservation against the `PodGroup` in `status.reservedFor` lifts the 256-item Pod limit for shared fabric/NVLink/MIG domains. Per-replica unique GPU-NIC pairs still use per-Pod `ResourceClaimTemplate`, and topology-aware placement for `PodGroup` claims is deferred to **KEP-5732**.

### 3. Kueue + DRA + `PodGroup` Division of Responsibility

- **Kueue's Role (`v1.1+` / `v1.2+`)**: KEP-4671 explicitly marks multi-tenant fairness and multi-queue borrowing as **Non-Goals** for `kube-scheduler`. Kueue holds jobs in `spec.suspend=true` inside a `LocalQueue` → `ClusterQueue` mapped to `ResourceFlavor` pools (e.g., `homelab-gpu-local` vs `cloud-burst-spot`), verifies quota + capacity, and flips `spec.suspend=false` atomically.
- **Kueue DRA Quota Accounting**: Kueue `1.1+` introduced Beta `ResourceClaimTemplate` quota integration, and **Kueue `1.2+`** enabled `KueueDRAIntegrationExtendedResource` by default, closing the historical accounting gap where DRA claims bypassed Kueue GPU quotas.

## Operational Decision Matrix for `fleet`

| Pattern                                      | Control-Plane Primitive                                                    | When to Use on `fleet`                                                             | Key Caveat / Limit                                                                          |
| :------------------------------------------- | :------------------------------------------------------------------------- | :--------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------ |
| Multi-tenant GPU quotas & borrowing          | **Kueue** (`ClusterQueue`, `LocalQueue`, `ResourceFlavor`)                 | All shared GPU/batch workloads across `fleet` namespaces                           | Must run Kueue `1.2+` for default DRA extended-resource quota accounting                    |
| Atomic all-or-nothing gang placement         | **`PodGroup` (`scheduling.k8s.io/v1beta1`)** + `disruptionMode: {all: {}}` | Distributed vLLM/ComfyUI/training gangs that stall if partially scheduled          | Requires `v1.37+`; non-terminal Pods block `PodGroup` finalizer deletion                    |
| Shared fabric / MIG / NVLink domain (>1 Pod) | **`PodGroup`-level `ResourceClaimTemplate`** (KEP-5729)                    | Multi-Pod workers sharing one logical device or fabric slice (>256 Pods supported) | Pod `resourceClaims` fields must exact-match `PodGroup`; topology placement awaits KEP-5732 |
| Independent per-replica GPU or GPU+NIC pair  | **Per-Pod `ResourceClaimTemplate`**                                        | Stateless inference replicas or single-GPU CI runners                              | Subject to standard per-Pod claim lifecycle (1 claim per Pod)                               |

## Breaking Migration Checklist (`v1.36` → `v1.37`)

1. **Audit etcd for Stale `v1alpha2` Objects**: Before upgrading `fleet` to `Kubernetes v1.37`, scan etcd and GitOps manifests for `scheduling.k8s.io/v1alpha2` `Workload` or `PodGroup` objects (`v1alpha2` was replaced by `v1beta1` / `v1alpha3`).
2. **Rename `disruptionMode` Values**: Update every manifest from `PodGroup` → `all` and `Pod` → `single` to match the `v1beta1` schema (aligned across `PodGroup` and `CompositePodGroup`).
3. **Feature-Gate Ordering (`DRAWorkloadResourceClaims`)**: Ensure `DRAWorkloadResourceClaims` is enabled across `kube-apiserver`, `kube-controller-manager`, `kube-scheduler`, and `kubelet`. Enabling it retroactively requires restarting `kube-controller-manager` and recreating any pre-existing `PodGroup`/Pods so shared claims bind cleanly.
4. **Finalizer Hygiene**: Monitor `Pending` or `Unknown` Pods inside completed gangs; the `PodGroup` finalizer blocks deletion until every referencing Pod reaches `Succeeded` or `Failed`.

## Verified Facts vs Vendor Claims vs Speculation

- **Verified Facts**:
  - `Kubernetes v1.37` ("Garhwal", Aug 26, 2026; Sep 8, 2026 scheduling blog) promoted `Workload` and `PodGroup` to `scheduling.k8s.io/v1beta1` (replacing `v1alpha2` with `v1alpha3` for alpha fields), renamed `disruptionMode` from `PodGroup`/`Pod` to `all`/`single`, added native `PodGroup` queueing, made `minCount` mutable, merged `WorkloadAwarePreemption` into `GenericWorkload` with single-pass preemption + single-Pod preemption awareness of `disruptionMode: {all: {}}`, and promoted `DRAWorkloadResourceClaims` (KEP-5729) to Beta.
  - KEP-5729 lifts the 256-Pod `status.reservedFor` limit for shared `PodGroup` `ResourceClaims` while requiring exact-match `pod.spec.resourceClaims` fields and deferring topology-aware placement to KEP-5732.
  - Kueue `1.1+` added Beta `ResourceClaimTemplate` DRA integration and Kueue `1.2+` enabled `KueueDRAIntegrationExtendedResource` by default.
- **Vendor / Industry Claims**:
  - Cast AI's 2026 State of Kubernetes Optimization Report (Sep 25, 2026) cites 5% average cluster GPU utilization across 23,000 clusters (2% AKS, 5% EKS, 6% GKE) and claims teams combining MIG partitioning with DRA on H100s cut required GPUs from 100 down to 25–75 for equivalent workloads.
- **Speculation & Open Verification**:
  - Exact end-to-end latency and preemption behavior of Kueue `1.2+` + `v1.37` `PodGroup` (`v1beta1`) on `fleet`'s homelab GPU nodes (with NVIDIA/AMD DRA drivers on Talos/NixOS) should be validated in a staging `ClusterQueue` before migrating production inference workloads.

## Cross-Platform, Wasm & Android Implications

- Server-side Kubernetes control-plane architecture (`amd64`/`arm64` cluster nodes); Wasm and Android clients (`id`, `Launchpad`) benefit indirectly through predictable queue visibility (`LocalQueue` status) and fewer stuck `Pending` remote GPU jobs.

## Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`Fleet`**: Directly pairs Kueue `1.2+` (fair-share quotas and spot/homelab `ResourceFlavor` borrowing) with `Kubernetes v1.37` `PodGroup` (`v1beta1`) + KEP-5729 so multi-Pod GPU inference and batch jobs never deadlock in partial-allocation `Pending` states.
- **`Launchpad` & `Super`**: Gives `Launchpad` AI/build pipelines and `Super` inference workers deterministic gang admission and zero-zombie-pod queuing without custom scheduling controllers.
- **`id` & `Roc`**: Cleaner remote GPU job submission and status reporting when `id` or `Roc` tooling dispatches heavy compute or asset-generation batches to `Fleet`.

## Primary Citations

- [Kubernetes Blog — `Kubernetes v1.37: Advancing Workload-Aware Scheduling` (Sep 8, 2026)](https://kubernetes.io/blog/2026/09/08/kubernetes-v1-37-advancing-workload-aware-scheduling/)
- [Kubernetes Blog — `Kubernetes v1.37: Garhwal` Release Notes (Aug 26, 2026)](https://kubernetes.io/blog/2026/08/26/kubernetes-v1-37-release/)
- [Kubernetes Blog — `Kubernetes v1.36: Advancing Workload-Aware Scheduling` (May 13, 2026)](https://kubernetes.io/blog/2026/05/13/kubernetes-v1-36-advancing-workload-aware-scheduling/)
- [Cast AI Blog — Kueue and DRA: GPU Job Queueing in Kubernetes (Sep 25, 2026)](https://cast.ai/blog/kueue-gpu-scheduling-cost/)
- [Google Cloud / Medium — Everything New With `Kubernetes 1.37` Upgrade Notes (Sep 8, 2026)](https://medium.com/google-cloud/upgrades-everything-new-with-kubernetes-1-37-8039ce34fc6b)
- [Companion Catalog Article — `Kubernetes v1.37` Workload / `PodGroup` & KEP-5729 Deep Dive](./kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026.md)
