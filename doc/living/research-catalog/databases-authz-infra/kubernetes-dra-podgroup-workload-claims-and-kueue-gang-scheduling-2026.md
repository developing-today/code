# Kubernetes v1.37 Workload / `PodGroup` (`v1beta1`), DRA Workload `ResourceClaims` (KEP-5729) & Kueue Gang Scheduling (2026)

- **Slug**: `kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026`
- **Category**: Kubernetes Scheduling, Dynamic Resource Allocation & Gang Queuing
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Kubernetes 1.37 `PodGroup` DRA Claims & Kueue for `fleet` GPU Starter](./k8s-137-podgroup-dra-claims-and-kueue-for-fleet-gpu-starter.md)
  - [Kubernetes v1.36 DRA: Prioritized Lists, Partitionable GPUs & Device Taints (2026)](./kubernetes-136-dra-prioritized-lists-partitionable-gpus-and-device-taints-2026.md)
  - [Kueue, Karpenter CapacityBuffers & PSI Contention (2026)](./kueue-karpenter-capacitybuffers-and-psi-contention-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

**Kubernetes v1.37** (Sep 2026) graduated both native **Workload / `PodGroup` gang scheduling (`scheduling.k8s.io/v1beta1`, KEP-4671)** and **DRA Workload `ResourceClaim` support (`DRAWorkloadResourceClaims`, KEP-5729)** to **Beta** ([Kubernetes v1.37 Blog — Sep 8, 2026](https://kubernetes.io/blog/2026/09/08/kubernetes-v1-37-advancing-workload-aware-scheduling/), [KEP-4671](https://www.kubernetes.dev/resources/keps/4671/), [KEP-5729](https://www.kubernetes.dev/resources/keps/5729/)). Together, they close two long-standing gaps for distributed GPU/AI and stateful-batch workloads: `kube-scheduler` now queues and preempts `PodGroup` objects atomically as first-class scheduling units, while DRA can auto-generate and share a single `ResourceClaim` across an entire `PodGroup` beyond the legacy 256-Pod `status.reservedFor` limit—leaving multi-tenant fairness and queue admission cleanly in **Kueue**.

## 2. KEP-4671: `Workload` & `PodGroup` Graduation in v1.37

| Capability                  | v1.36 (Alpha)                                                                                                                             | v1.37 (`v1beta1` Beta)                                                                                                                               | Operational Impact                                                                                                                                                                                        |
| --------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **API & `disruptionMode`**  | `v1alpha2`; modes named `PodGroup` / `Pod`                                                                                                | Promoted to `v1beta1` (`v1alpha2` replaced by `v1alpha3`); modes renamed to `all` / `single`                                                         | Breaking alpha migration; aligns naming across `PodGroup` and `CompositePodGroup` ([K8s v1.37 Blog](https://kubernetes.io/blog/2026/09/08/kubernetes-v1-37-advancing-workload-aware-scheduling/))         |
| **Scheduling Queue**        | Member Pods queued individually                                                                                                           | **Native `PodGroup` queueing** (only top-level `PodGroup` queued)                                                                                    | Eliminates per-Pod queue fragmentation and sets up group-level queueing policies ([K8s v1.37 Blog](https://kubernetes.io/blog/2026/09/08/kubernetes-v1-37-advancing-workload-aware-scheduling/))          |
| **Elasticity (`minCount`)** | Immutable                                                                                                                                 | **Mutable `minCount`**                                                                                                                               | Controllers can expand or gracefully degrade gang size without killing scheduled Pods ([K8s v1.37 Blog](https://kubernetes.io/blog/2026/09/08/kubernetes-v1-37-advancing-workload-aware-scheduling/))     |
| **Preemption**              | Separate `WorkloadAwarePreemption` gate; re-ran scheduler per victim reprieval; single-Pod preemption ignored `PodGroup` `disruptionMode` | Merged into `GenericWorkload`; single-pass preemption simulation + reprieval; default single-Pod preemption now respects `disruptionMode: {all: {}}` | Faster preemption and prevents single-Pod preemptors from partially breaking atomic gangs ([K8s v1.37 Blog](https://kubernetes.io/blog/2026/09/08/kubernetes-v1-37-advancing-workload-aware-scheduling/)) |

- **Object Creation & Cleanup Contract**: Controllers must create `Workload` → `PodGroup` → Pods referencing `spec.schedulingGroup.podGroupName`. A dedicated finalizer blocks `PodGroup` deletion until every referencing Pod reaches `Succeeded` or `Failed`, preventing name-reuse races ([KEP-4671](https://www.kubernetes.dev/resources/keps/4671/)).

## 3. KEP-5729: Shared DRA `ResourceClaims` for `PodGroups`

Enabled via `DRAWorkloadResourceClaims` (Alpha in v1.36, promoted to Beta in v1.37 via `kubernetes#140334`) ([Enhancements #5729](https://github.com/kubernetes/enhancements/issues/5729?timeline_page=1), [DRA API Docs — Nov 17, 2026](https://kubernetes.io/docs/concepts/resource-management/dynamic-resource-allocation/dra-api/)):

- **Lifecycle Automation**: Attaching a `ResourceClaimTemplate` to a `PodGroup` causes `kube-controller-manager` to generate one `ResourceClaim` owned by the `PodGroup`, shared by all member Pods, and unlocked for garbage collection once deallocated ([KEP-5729](https://www.kubernetes.dev/resources/keps/5729/)).
- **Exact-Match Binding Semantics**: A Pod binds to its `PodGroup`'s shared claim only when `name`, `resourceClaimName`, and `resourceClaimTemplateName` in `pod.spec.resourceClaims` **exact-match** the `PodGroup`'s `spec.resourceClaims`; otherwise `kube-scheduler` reserves/generates a per-Pod claim ([DRA API Docs](https://kubernetes.io/docs/concepts/resource-management/dynamic-resource-allocation/dra-api/)).
- **Scale Beyond 256 Pods**: Recording reservation at the `PodGroup` level in `status.reservedFor` lifts the 256-Pod ceiling for large shared devices (e.g., virtual devices representing a topological NVLink/fabric domain) ([KEP-5729](https://www.kubernetes.dev/resources/keps/5729/)).
- **Explicit Limits**: KEP-5729 solves **shared** group claims, not per-replica unique GPU-NIC pairs (which still use per-Pod `ResourceClaimTemplate`), and defers topology-aware node placement of `PodGroup` claims to **KEP-5732** ([Enhancements #5729](https://github.com/kubernetes/enhancements/issues/5729?timeline_page=1)).

## 4. Division of Responsibility with Kueue

KEP-4671 explicitly lists multi-tenant fairness and multiple workload queues as **Non-Goals** in `kube-scheduler`—stating that **Kueue** and **Volcano.sh** continue to own cluster-wide admission, quota borrowing, and fair-share queuing above `PodGroup` ([KEP-4671](https://www.kubernetes.dev/resources/keps/4671/)). In practice, Kueue admits a `Workload` when cluster quota is available and hands off atomic placement and DRA claim allocation to `kube-scheduler`.

## 5. Failure Modes & Operational Guardrails

- **Feature-Gate Restart Trap**: Enabling `DRAWorkloadResourceClaims` retroactively requires restarting `kube-controller-manager`; if a PodGroup was created before enablement, Pods and PodGroup must be recreated to bind cleanly ([KEP-5729](https://www.kubernetes.dev/resources/keps/5729/)).
- **Finalizer Stuck Deletion**: Non-terminal Pods (e.g., stuck in `Pending` or `Unknown`) hold the `PodGroup` finalizer indefinitely until terminated ([KEP-4671](https://www.kubernetes.dev/resources/keps/4671/)).
- **Alpha-to-Beta Schema Break**: Any v1.36 manifests using `scheduling.k8s.io/v1alpha2` or `disruptionMode: PodGroup`/`Pod` must migrate to `v1beta1` (`all`/`single`) before upgrading to v1.37 ([K8s v1.37 Blog](https://kubernetes.io/blog/2026/09/08/kubernetes-v1-37-advancing-workload-aware-scheduling/)).

## 6. Project Relevance (`fleet`, `super`, Homelab GPUs)

- **`fleet` & Homelab GPU Clusters**: Pair **Kueue** (tenant quotas & preemption policy) with **Kubernetes v1.37 `PodGroup` (`v1beta1`) + KEP-5729** for multi-pod distributed inference or ComfyUI worker pools sharing a fabric/GPU partition, while keeping per-Pod `ResourceClaimTemplates` for independent single-GPU workers.
- **Cross-Platform / Wasm / Android**: Server-side Kubernetes control-plane primitive; no direct Wasm/Android runtime impact beyond cleaner API guarantees for remote GPU job submission from `id` or `launchpad`.

## 7. Primary Citations

- [Kubernetes v1.37: Advancing Workload-Aware Scheduling (Sep 8, 2026)](https://kubernetes.io/blog/2026/09/08/kubernetes-v1-37-advancing-workload-aware-scheduling/)
- [KEP-4671: Gang Scheduling using Workload Object](https://www.kubernetes.dev/resources/keps/4671/)
- [KEP-5729: DRA: ResourceClaim Support for Workloads](https://www.kubernetes.dev/resources/keps/5729/)
- [kubernetes/enhancements #5729 Tracking Issue](https://github.com/kubernetes/enhancements/issues/5729?timeline_page=1)
- [DRA API Objects — Kubernetes Documentation (Nov 17, 2026)](https://kubernetes.io/docs/concepts/resource-management/dynamic-resource-allocation/dra-api/)
