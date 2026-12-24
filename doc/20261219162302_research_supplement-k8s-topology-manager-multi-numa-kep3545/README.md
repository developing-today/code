# Research Supplement: Kubernetes KEP-3545 -- Improved Multi-NUMA Alignment in Topology Manager

- **Batch**: `21513-b402` (Track F, cells `F532-F534`)
- **Primary Sources**:
  - Kubernetes Enhancements Tracking Issue KEP-3545: <https://github.com/kubernetes/enhancements/issues/3545>
  - Related SIG-Node Topology Manager Policy Options reference (KEP-5554 citing KEP-3545 GA status): <https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/5554-in-place-update-pod-resources-alongside-static-cpu-manager-policy/README.md>

## 1. Multi-NUMA Hint Scoring with `prefer-closest-numa-nodes`

On multi-socket servers where a container's CPU, memory, or device request cannot fit on a single NUMA node, kubelet's default Topology Manager hint selection minimizes only the count of NUMA nodes without distinguishing between adjacent and distant NUMA hops.

KEP-3545 introduces the `prefer-closest-numa-nodes` kubelet `TopologyManagerPolicyOptions` setting (graduated to GA and visible by default in Kubernetes v1.32+). When `prefer-closest-numa-nodes=true` is enabled, Topology Manager evaluates candidate multi-NUMA bitmasks by computing the average pairwise ACPI SLIT distance across the NUMA nodes in each candidate mask, favoring masks with the lowest average inter-node distance.

## 2. Operational Trade-Offs and Policy Composition

- **Latency-Sensitive Multi-Socket Workloads**: Selecting closer NUMA pairs reduces cross-socket interconnect traffic for workloads that must span two or more NUMA nodes.
- **Composability**: `prefer-closest-numa-nodes` acts as a policy modifier alongside existing Topology Manager policies (`best-effort`, `restricted`, `single-numa-node`) and serves as the pattern for subsequent NUMA-aware policy options (such as KEP-6007).

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Kubernetes KEP URLs resolve.
