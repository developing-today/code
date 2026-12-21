# Research Supplement: Kubernetes Memory Manager -- `Static` Policy, NUMA Groups & `reservedMemory`

- **Batch**: `21513-b175` (`code-producer-seat`)
- **Track / Cells**: Track F (`F229`-`F231`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the official Kubernetes documentation for [Control Memory Management Policies on a Node](https://kubernetes.io/docs/tasks/administer-cluster/memory-manager/), [Resource Managers](https://kubernetes.io/docs/concepts/resource-management/resource-managers/), and [Kubernetes Memory Manager Architecture](https://kubernetes.io/blog/2021/08/11/kubernetes-1-22-feature-memory-manager-moves-to-beta/), detailing how the kubelet Memory Manager guarantees NUMA-local memory and hugepages for latency-sensitive `Guaranteed` pods.

## 2. Policies & QoS Eligibility (`F229`)

- **Feature maturity**: First introduced in Kubernetes v1.21 and stable (GA, enabled by default) since Kubernetes v1.32.
- **Three kubelet `memoryManagerPolicy` modes**:
  - `None` (default): Returns the default topology hint with no NUMA affinity preference.
  - `Static` (Linux only): Provides guaranteed memory and hugepages allocation from a minimum number of NUMA nodes for `Guaranteed` QoS pods. For `BestEffort` or `Burstable` pods, it returns the default hint and does not reserve memory in its internal `NodeMap`.
  - `BestEffort` (Windows only): Tracks memory availability in the internal node map and makes best-effort NUMA placement without Linux-style hard memory pinning.
- **NUMA groups**: When a `Guaranteed` pod's memory request exceeds a single NUMA node's capacity, Memory Manager forms a multi-node NUMA group with extended capacity rather than scattering pages arbitrarily.

## 3. Topology Manager Coordination & Admission Flow (`F230`)

- **Hint Provider protocol**: During pod admission, kubelet invokes `TopologyManager.Admit()`, which queries `GetTopologyHints()` across all hint providers (CPU Manager, Device Manager, Memory Manager), selects an aligned NUMA affinity, and calls `Allocate()` on each provider.
- **CRI enforcement**: Memory Manager updates its internal allocation state and supplies the chosen NUMA node set back to kubelet so the container is created via CRI with NUMA-aligned memory constraints.
- **Pod-level resource managers**: On Linux nodes using `Static` CPU and `Static` Memory Manager policies, pod-level `.spec.resources` support allows either a unified pod-scoped NUMA bubble or container-scoped exclusive allocations capped by the pod ceiling.

## 4. `reservedMemory` Invariants & Pitfalls (`F231`)

- **Obligatory `reservedMemory` under `Static`**: Whenever any node-allocatable reservation is non-zero -- and the default `evictionHard` threshold is `100Mi` -- operators MUST configure `reservedMemory` in kubelet config (specifying `numaNode` and `limits` for `memory` or `hugepages-<size>`).
- **Exact sum rule**: Total `reservedMemory` for a resource type must match `NodeAllocatable` reservations (`kube-reserved + system-reserved + eviction-hard`), and must be strictly greater than zero for `memory`; omitting the default `100MiB` hard eviction threshold prevents kubelet from starting Memory Manager.
- **Invalid configurations rejected at startup**: Duplicate `(numaNode, resource)` entries, zero limits, non-existent hardware NUMA node IDs, or resource names other than `memory` / existing `hugepages-<size>`.

## 5. Actionable Engineering Takeaways

1. **Always include `evictionHard` (default `100Mi`) when sizing `reservedMemory` for `Static` policy**: Prevents kubelet startup failures during node rollouts.
2. **Pair `Static` Memory Manager with `Static` CPU Manager and Topology Manager (`single-numa-node` or `restricted`)**: Ensures CPU cores, hugepages, and memory stay co-located on the same NUMA domain.
3. **Avoid mixing `Guaranteed` NUMA-pinned workloads with high-churn memory fragmentation without node pools**: Memory Manager does not live-migrate or defragment already-running pods across NUMA nodes.

## 6. References

- [Kubernetes Documentation: Control Memory Management Policies on a Node](https://kubernetes.io/docs/tasks/administer-cluster/memory-manager/)
- [Kubernetes Documentation: Resource Managers](https://kubernetes.io/docs/concepts/resource-management/resource-managers/)
- [Kubernetes Blog: Kubernetes Memory Manager Internals](https://kubernetes.io/blog/2021/08/11/kubernetes-1-22-feature-memory-manager-moves-to-beta/)
