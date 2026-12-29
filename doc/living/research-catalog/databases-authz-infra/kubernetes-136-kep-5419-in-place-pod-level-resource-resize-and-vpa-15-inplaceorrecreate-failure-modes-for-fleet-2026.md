# Kubernetes `1.36` `KEP-5419` In-Place Pod-Level Resource Resize (Beta) & VPA `1.5`–`1.7` `InPlaceOrRecreate` Failure Modes for `Fleet`, `Super`, and Talos

- **Category**: Databases, AuthZ & Infra (Lane 4)
- **Last Researched**: 2026-12-25
- **Next Refresh**: 2027-06-25
- **Tracking**: Refs #20785
- **Relevance**: High — `Fleet` & `Super` Kubernetes/Talos Linux clusters, stateful databases (CloudNativePG, CockroachDB, Turso/libSQL), AuthZ sidecars/proxies (SpiceDB, Envoy/Cilium), and agent-sandbox "soft-pause" vertical scaling

## 1. Executive Summary

Container-level In-Place Pod Resize (`KEP-1287`) reached **GA in Kubernetes `1.35`** (Dec 2025), lifting the earlier prohibition on memory-limit decreases and stabilizing the `resize` subresource (`kubectl patch pod --subresource resize`) and `PodResizePending` / `PodResizeInProgress` conditions ([Kubernetes Blog — v1.35 GA](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)). Four months later, **Kubernetes `1.36`** (Apr 2026) graduated **`KEP-5419` (`InPlacePodLevelResourcesVerticalScaling`)** to **Beta (enabled by default)**, allowing operators and autoscalers to resize the aggregate Pod-level CPU and memory budget (`.spec.resources`, Beta default-on since `1.34`) on running multi-container Pods without restarting containers ([Kubernetes Blog — v1.36 Beta](https://kubernetes.io/blog/2026/04/30/kubernetes-v1-36-inplace-pod-level-resources-beta/); [KEP-5419](https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/5419-pod-level-resources-in-place-resize/README.md)).

Paired with **Vertical Pod Autoscaler (VPA) `1.5`–`1.7`** — which introduced **`InPlaceOrRecreate` (`AEP-4016`, Beta in `1.5.0`, GA in `1.7.0`)** and **`CPUStartupBoost` (`AEP-7862`, Alpha in `1.7.0+`)** — Kubernetes now supports low-disruption vertical elasticity for databases, sidecar-heavy Pods, and bursty agent sandboxes ([JavaPro — Nov 2026](https://javapro.io/2026/11/18/the-next-chapter-of-kubernetes-and-java-java-apps-and-dynamic-resource-allocation/); [Alikhil — Dec 2025](https://alikhil.dev/posts/in-place-pod-resize/)). However, **in-place resize is best-effort, not a universal substitute for capacity planning**: tightly bin-packed nodes still trigger VPA evict-and-recreate fallbacks, memory-limit decreases rely on a best-effort Kubelet check that can still OOM-kill runtimes with inelastic heaps, `Guaranteed` Pods under static CPU/Memory Manager policies or swap-enabled nodes are rejected as `Infeasible`, and known Kubelet-scheduler race conditions remain open in `1.36`.

## 2. Architecture & Actuation Mechanics (`KEP-1287` + `KEP-5419`)

### 2.1 Mutable Desired Spec vs. Actual Status & Conditions

- **Desired vs. Actual**: `.spec.resources` (Pod-level budget) and `.spec.containers[*].resources` (container-level) represent desired CPU/memory requests and limits; `.status.containerStatuses[*].resources` and Pod status `Resources` report actual allocated/actuated values ([Kubernetes Blog — v1.33 Beta](https://kubernetes.io/blog/2025/05/16/kubernetes-v1-33-in-place-pod-resize-beta/); [KEP-5419](https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/5419-pod-level-resources-in-place-resize/README.md)).
- **`resize` Subresource**: Updates must target the Pod `resize` subresource (`kubectl edit/patch pod <name> --subresource resize`, requiring `kubectl v1.32+`). The legacy `status.resize` field is deprecated in favor of two Pod conditions:
  - `PodResizePending`: Kubelet cannot grant the resize immediately (`reason: Deferred` when node headroom is temporarily insufficient; `reason: Infeasible` when permanently impossible on the node).
  - `PodResizeInProgress`: Kubelet accepted and allocated the resize and is actuating cgroup updates through the container runtime (`reason: Error` surfaces runtime actuation failures).
- **Deferred Retry Ordering**: When a node frees capacity, Kubelet retries `Deferred` resizes strictly by: (1) `PriorityClass`, (2) QoS class (`Guaranteed` ahead of `Burstable`), and (3) longest `Deferred` duration first ([Kubernetes Blog — v1.35 GA](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/); [Palark — Nov 2025](https://palark.com/blog/in-place-pod-resizing-kubernetes/)).

### 2.2 Strict 4-Step Pod + Container Cgroup Actuation Order (`KEP-5419`)

When a single resize request modifies both the Pod-level cgroup (`.spec.resources`) and individual container cgroups (`.spec.containers[*].resources`), [KEP-5419](https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/5419-pod-level-resources-in-place-resize/README.md) enforces a deterministic 4-phase actuation order per resource (CPU, memory) to prevent transient cgroup hierarchy violations (where a child container's limit momentarily exceeds its parent Pod cgroup):

1. **Increase Pod-level cgroup** (if the Pod budget is growing)
2. **Decrease container resources** (freeing headroom inside the Pod envelope)
3. **Decrease Pod-level cgroup** (if the Pod budget is shrinking)
4. **Increase container resources** (expanding containers into the updated Pod envelope)

Pod-level `.spec.resources` and container-level `.spec.containers[*].resources` coexist cleanly; container-level limits still bound that specific container while sharing the Pod-level pool ([ScaleOps — May 2026](https://scaleops.com/blog/kubernetes-1-36/)).

### 2.3 Graduation & Feature Matrix (`1.33` → `1.38`)

| Capability / Proposal                            | Status (`1.35` / `1.36`)                       | Feature Gate / Mode                        | Target GA / Notes                                                     |
| :----------------------------------------------- | :--------------------------------------------- | :----------------------------------------- | :-------------------------------------------------------------------- |
| **Container-Level In-Place Resize (`KEP-1287`)** | **GA (`v1.35`)**                               | `InPlacePodVerticalScaling` (locked on)    | Stable; memory decreases permitted with best-effort OOM check         |
| **Pod-Level In-Place Resize (`KEP-5419`)**       | Alpha (`1.35`) → **Beta (`1.36`, default-on)** | `InPlacePodLevelResourcesVerticalScaling`  | GA target **`v1.38`**; CPU & memory only                              |
| **VPA `InPlaceOrRecreate` (`AEP-4016`)**         | Beta (`VPA 1.5.0`) → **GA (`VPA 1.7.0`)**      | `updateMode: InPlaceOrRecreate`            | Requires K8s `1.33+`; falls back to eviction if node is full          |
| **VPA `CPUStartupBoost` (`AEP-7862`)**           | **Alpha (`VPA 1.7.0+`)**                       | `CPUStartupBoost` feature gate             | Temporarily multiplies startup CPU; scales down in-place once `Ready` |
| **Exclusive Memory Static Policy**               | Opt-in (`default: false` in `1.34+`)           | `InPlacePodVerticalScalingExclusiveMemory` | Required if using Memory Manager `Static` policy                      |

## 3. Production Failure Modes & Operational Guardrails

| Failure Mode                                       | Trigger Condition                                                                                                                                                                       | Runtime Impact                                                                                                                                                                                                                                                                                                                           | Mitigation for `Fleet` / Talos                                                                                                                                                                               |
| :------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Memory-Shrink OOM-Kill**                         | Shrinking memory limit with `resizePolicy: NotRequired` while usage spikes past Kubelet's best-effort check, or on runtimes that never uncommit heap (JVM, Python, un-tuned allocators) | Instant Linux kernel OOM-kill                                                                                                                                                                                                                                                                                                            | Use `resizePolicy: RestartContainer` for memory on JVM/Python workloads; for Rust (`id`/`Super`), configure `mimalloc`/`jemalloc` decay or cap VPA to `controlledResources: ["cpu"]` / `Off` on stateful DBs |
| **Silent Eviction Fallback (`InPlaceOrRecreate`)** | Tightly bin-packed node lacks unallocated headroom for VPA's recommended bump                                                                                                           | VPA falls back from in-place patch to Pod eviction & reschedule (defeating zero-downtime expectations)                                                                                                                                                                                                                                   | Maintain 10–15% node headroom on stateful pools or alert on `kubelet_pod_pending_resizes{reason="deferred"}` before VPA eviction fires                                                                       |
| **Infeasible Static-Policy / Swap Rejection**      | `Guaranteed` Pod on `CPUManager`/`MemoryManager` `static` policy, static Pod, or swap-enabled node (`swap_limitation`)                                                                  | Resize permanently marked `PodResizePending (Infeasible)`; counted in `kubelet_pod_infeasible_resizes_total`                                                                                                                                                                                                                             | Keep Talos worker swap disabled (`NodeSwap` off) and exempt `Guaranteed` pinned-CPU workloads from VPA in-place memory/CPU updates                                                                           |
| **Kubelet-Scheduler Race Condition**               | Concurrent scheduler binding of a new Pod while Kubelet actuates an in-place resize on the same node                                                                                    | Overcommitment or unexpected `Deferred` state (explicitly noted as unresolved in both [v1.35 GA blog](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/) and [KEP-5419 Non-Goals](https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/5419-pod-level-resources-in-place-resize/README.md)) | Monitor `kubelet_pod_deferred_resize_duration_seconds`; avoid aggressive sub-minute resize loops on saturated nodes                                                                                          |
| **HPA + VPA Metric Conflict**                      | Running HPA and VPA concurrently on the same CPU or memory metric                                                                                                                       | Oscillating scale-up/scale-down loops ([DevZero — Jul 2026](https://www.devzero.io/blog/best-kubernetes-vpa-alternatives-production))                                                                                                                                                                                                    | Drive HPA strictly from custom/request-rate/queue metrics when VPA manages CPU/memory, or separate HPA-managed stateless tiers from VPA-managed stateful tiers                                               |
| **Immutable QoS & Pre-Upgrade Pod Skew**           | Expecting QoS class to promote from `Burstable` → `Guaranteed`, or resizing `.spec.resources` on Pods created before the `1.36` cluster upgrade                                         | QoS class stays fixed for Pod lifetime; pre-upgrade Pods must be drained and recreated before Pod-level resize works ([KEP-5419 Upgrade Strategy](https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/5419-pod-level-resources-in-place-resize/README.md))                                                              | Drain/roll Pods after upgrading Talos/Kubernetes to `1.36+` before enabling Pod-level resize automation                                                                                                      |

## 4. Observability: Extended Kubelet Metrics (`KEP-5419`)

[KEP-5419](https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/5419-pod-level-resources-in-place-resize/README.md) extends Kubelet's `KEP-1287` metrics with `container_resources` and `pod_resources` boolean labels and introduces a unified requested-resizes counter (`level="pod"|"container"`, `resource="cpu"|"memory"`, `requirement="requests"|"limits"`, `operation="add"|"remove"|"increase"|"decrease"`), superseding deprecated `kubelet_container_requested_resizes_total`:

- `kubelet_pod_resize_duration_milliseconds` (Histogram, `success="true"|"false"`)
- `kubelet_pod_pending_resizes` (Gauge, `reason="deferred"|"infeasible"`, `priority_bucket`)
- `kubelet_pod_infeasible_resizes_total` (Counter, `reason_detail` in `guaranteed_pod_cpu_manager_static_policy`, `guaranteed_pod_memory_manager_static_policy`, `static_pod`, `swap_limitation`, `insufficient_node_allocatable`)
- `kubelet_pod_in_progress_resizes` (Gauge)
- `kubelet_pod_deferred_accepted_resizes_total` (Counter, `retry_trigger` in `periodic_retry`, `pod_resized`, `pod_updated`, `pods_added`, `pods_removed`)
- `kubelet_pod_deferred_resize_duration_seconds` (Histogram, `resolution="accepted"|"reverted"|"terminated"`, `priority_bucket`)

## 5. Concrete Relevance to `Fleet`, `Super`, and Talos Linux

1. **Multi-Container Stateful Pods (CloudNativePG + Exporter/Proxy, SpiceDB + Envoy)**: With `KEP-5419` Beta default-on in Kubernetes `1.36`, `Fleet` can assign an aggregate Pod-level `.spec.resources` budget to a database or AuthZ Pod and expand CPU in-place during compaction, index builds, or bursty ReBAC check storms without restarting the primary container or severing LINSTOR/DRBD or Raft/PostgreSQL connections.
2. **Rust / Roc / Agent-Sandbox "Soft-Pause" (`Super` & `id`)**: Unlike JVM/Python runtimes, native Rust services can safely exploit CPU-only in-place downscaling (and `AEP-7862` `CPUStartupBoost` for cold-start compilation/indexing bursts) without `RestartContainer`. Keeping idle agent sandboxes shrunk in-place rather than terminated cuts cold-start latency while reclaiming CPU shares on Talos homelab nodes.
3. **Conservative Memory Policy for Databases**: For CloudNativePG, CockroachDB, and Turso/libSQL Pods, keep VPA in `Off` or `Initial` mode for **memory** (or restrict `InPlaceOrRecreate` to **CPU-only** with `maxAllowed` caps) until runtime-enforced OOM-safe memory shrink lands, avoiding unexpected `InPlaceOrRecreate` eviction fallbacks or OOM-kills during buffer-pool spikes.

## 6. Related Research Catalog Articles

- [Kubernetes 1.35 ("Timbernetes"): Stable In-Place Pod Resize, Memory Decrease, Gang Scheduling & cgroup v1 Phaseout (2026)](./kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md)
- [Kubernetes 1.35 In-Place Resize and Gateway API Migration for Talos](./kubernetes-135-in-place-resize-and-gateway-api-migration-for-talos.md)
- [Kubernetes 1.36 to 1.38: DRA, CGO-Free Kubelet & Gateway API (2026)](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md)
- [Kubernetes 1.36 DRA Prioritized Lists, Partitionable GPUs & Device Taints (2026)](./kubernetes-136-dra-prioritized-lists-partitionable-gpus-and-device-taints-2026.md)
- [DirtyWrap (`CVE-2026-145930`) Linux kTLS Container Escape & Talos 1.15.0 GA Hardening (2026)](./dirtywrap-cve-2026-145930-linux-ktls-container-escape-and-talos-115-0-ga-hardening-2026.md)
- [CloudNativePG 1.30 with pgvector and LINSTOR on Talos Homelab](./cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md)

## 7. Primary Sources

- [Kubernetes Blog (Apr 30, 2026) — Kubernetes v1.36: In-Place Vertical Scaling for Pod-Level Resources (Beta)](https://kubernetes.io/blog/2026/04/30/kubernetes-v1-36-inplace-pod-level-resources-beta/)
- [GitHub `kubernetes/enhancements` — KEP-5419: In-Place Pod-Level Resources Resize](https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/5419-pod-level-resources-in-place-resize/README.md)
- [Kubernetes Blog (Dec 19, 2025) — Kubernetes 1.35: In-Place Pod Resize Graduates to Stable](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)
- [Kubernetes Blog (May 16, 2025) — Kubernetes v1.33: In-Place Pod Resize Graduated to Beta](https://kubernetes.io/blog/2025/05/16/kubernetes-v1-33-in-place-pod-resize-beta/)
- [ScaleOps (May 12, 2026) — Kubernetes 1.36 Resource Management: What Actually Changed](https://scaleops.com/blog/kubernetes-1-36/)
- [JavaPro (Nov 18, 2026) — Java Apps and Dynamic Resource Allocation (VPA `1.7.0` `InPlaceOrRecreate` GA & `AEP-7862` `CPUStartupBoost`)](https://javapro.io/2026/11/18/the-next-chapter-of-kubernetes-and-java-java-apps-and-dynamic-resource-allocation/)
- [DevZero (Jul 8, 2026) — Best Kubernetes VPA Alternatives for Production 2026](https://www.devzero.io/blog/best-kubernetes-vpa-alternatives-production)
- [Alikhil (Dec 28, 2025) — Kubernetes In-Place Pod Resize (`AEP-4016` & `AEP-7862`)](https://alikhil.dev/posts/in-place-pod-resize/)
- [Palark (Nov 12, 2025) — In-Place Pod Resizing in Kubernetes: How It Works and Limitations](https://palark.com/blog/in-place-pod-resizing-kubernetes/)
