# Research Supplement: Kubernetes KEP-4816 -- DRA: Prioritized Alternatives in Device Requests

- **Batch**: `21513-b577` (`code-producer-seat`)
- **Track / Items**: Track F (`F766-F768`)
- **Primary Sources**:
  - Kubernetes Enhancements SIG Scheduling KEP-4816 -- https://github.com/kubernetes/enhancements/blob/master/keps/sig-scheduling/4816-dra-prioritized-list/README.md
  - KEP-4816 Tracking Issue -- https://github.com/kubernetes/enhancements/issues/4816
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. Motivation and Core API Capability

Kubernetes Dynamic Resource Allocation (DRA) originally required each device request in a `ResourceClaim` to specify a single rigid set of selection criteria. In heterogeneous accelerator clusters (for example, workloads that prefer an H100 GPU but can fall back to an A100 or a different NIC/FPGA tier), operators had no declarative way to express ordered hardware preferences within a single claim.

KEP-4816 (`DRAPrioritizedList`, SIG Scheduling with SIG Node consulting) introduces support for a **"one-of" prioritized list of selection criteria** (`firstAvailable` subrequests) to satisfy a device request in a `ResourceClaim`. The scheduler evaluates subrequests in priority order and satisfies the request with the highest-priority alternative available on a candidate node.

## 2. Release Progression and Hardening Milestones

- **Alpha (Kubernetes 1.33)**: Initial `DRAPrioritizedList` implementation (k/k `#128586`) and documentation (`website#49869`).
- **Beta (Kubernetes 1.34)**: Promoted to Beta (`k/k #132767`, `website#51482`) alongside key allocator and scheduler refinements:
  - **Scheduler Scoring (`k/k #134711`)**: Added scoring support so nodes capable of satisfying higher-priority alternatives rank above nodes that only satisfy lower-priority fallbacks.
  - **`AllocationMode: All` in Subrequests (`k/k #131660`)**: Fixed handling when `AllocationMode: All` is used inside a prioritized subrequest.
  - **Large Device Count Allocation (`k/k #131662`)**: Fixed allocation failures when matching large numbers of devices.
- **Stable (Kubernetes 1.36 KEP / 1.37 default-on)**: Graduated to stable (`enhancements#5768`) and locked default-on (`k/k #139110`).

## 3. Cluster-Scheduling Specification Takeaways

1. **Ordered Fallback Without Pod Duplication**: Workload specs can encode hardware-tier fallbacks cleanly in one `ResourceClaim` rather than maintaining separate Deployments per accelerator SKU.
2. **Filter vs. Score Separation**: Correct prioritized-list scheduling requires both feasibility filtering (can _any_ alternative be satisfied?) and preference scoring (preferring nodes that satisfy earlier alternatives in the list).
3. **Subrequest Allocation-Mode Validation**: Spec validators should explicitly test `AllocationMode: All` and high-cardinality device counts inside prioritized subrequests to guard against combinatorial allocator regressions.
