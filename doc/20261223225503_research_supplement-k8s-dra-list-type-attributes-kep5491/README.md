# Research Supplement: Kubernetes KEP-5491 -- DRA: List Types for Attributes

- **Track / Cells**: Track F (`F799-F801`)
- **Batch**: `21513-b604` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes KEP-5491 (_DRA: List Types for Attributes_, SIG Scheduling / WG Device Management): https://www.kubernetes.dev/resources/keps/5491/
  - Enhancements Tracking Issue: https://github.com/kubernetes/enhancements/issues/5491

## 1. Motivation and Feature Gate

Dynamic Resource Allocation (DRA) previously restricted `DeviceAttribute` values in `ResourceSlice` objects to scalar types (`int`, `string`, `boolean`, `version`). Real hardware topologies frequently exhibit multi-valued attributes -- for example, a CPU or device adjacent to multiple PCIe root complexes, multi-capability accelerators, or devices belonging to multiple fabric domains.

KEP-5491 introduces typed list attributes for `DeviceAttribute` behind the `DRAListTypeAttributes` feature gate (Alpha in Kubernetes via k/k #137905; Beta promotion tracked for v1.38 via enhancements #6354 / k/k #144150), supporting lists of `int`, `string`, `boolean`, and `version` values.

## 2. Redefined `DeviceConstraint` Semantics

To support list-valued attributes while preserving backward compatibility and allocator monotonicity, KEP-5491 treats scalar attributes as single-element lists and generalizes `ResourceClaim` `DeviceConstraint` matching across a set of candidate devices:

- **`matchAttribute`**: Satisfied when the set intersection of the attribute values across all candidate devices in the constraint group is **non-empty** (`intersection(v_k) != empty`), generalizing scalar equality.
- **`distinctAttribute`**: Satisfied when the attribute value sets are **pairwise disjoint** across all candidate devices (`for all i != j, intersection(v_i, v_j) == empty`), generalizing scalar inequality (`v_i != v_j`).

This set-based formulation preserves monotonic constraint pruning in the DRA scheduler allocator, allowing partial allocations that violate intersection or disjointness to be rejected early during backtracking.

## 3. CEL Evaluation and `ResourceSlice` Size Budgets

- **CEL `.includes` helper**: KEP-5491 adds a `.includes` helper to the CEL standard lists library (k/k #140016) so `ResourceClaim` CEL selectors can concisely test list membership/inclusion against list-typed device attributes.
- **Stored expression compatibility**: Stored CEL expressions referencing list attributes remain evaluable in the `StoredExpressions` environment even if the `DRAListTypeAttributes` feature gate is disabled during rollback or downgrade (k/k #139395).
- **`ResourceSlice` size budget**: Because list attributes can expand object payload size, validation enforces the `ResourceSlice` size budget across list elements (k/k #143816) to protect API server and scheduler memory/etcd limits.

## 4. Verification Checklist for DRA Integrators

1. Confirm scalar-vs-list interoperability: a scalar attribute `x` behaves identically to `[x]` under both `matchAttribute` and `distinctAttribute`.
2. Verify scheduler backtracking behavior when `distinctAttribute` spans 3+ devices with overlapping multi-element lists (pairwise disjointness is stricter than non-empty global intersection negation).
3. Test feature-gate disablement paths with persisted `ResourceClaim` CEL selectors to confirm graceful evaluation under `StoredExpressions`.
