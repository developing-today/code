# Kubernetes KEP-5075: Dynamic Resource Allocation (DRA) Consumable Capacity

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track F (`F796-F798`)
- **Batch**: `21513-b602` (`offset-producer-seat`)

## 1. Enhancement Overview

Kubernetes KEP-5075 (SIG Scheduling / SIG Node; Alpha in Kubernetes v1.34 behind the `DRAConsumableCapacity` feature gate across `kube-apiserver`, `kube-scheduler`, `kube-controller-manager`, and `kubelet`) extends Dynamic Resource Allocation (DRA) so a single device advertised in a `ResourceSlice` can be shared across multiple `ResourceClaim` allocations by accounting for fractional or partitionable consumable capacities (such as virtual GPU memory fractions or network bandwidth).

## 2. API Additions & Accounting Invariants

1. **Multi-Allocation & Request Policy (`ResourceSliceSpec.Devices`)**:
   - A device opts into shared allocation via `AllowMultipleAllocations: true`.
   - `DeviceCapacity` gains a `RequestPolicy` defining either a discrete set of valid amounts or a bounded range (`min`, `max`, optional `chunkSize`) plus a mandatory `default` value.
   - Validation invariants: if `AllowMultipleAllocations` is unset or `false`, `RequestPolicy` MUST NOT be defined; when `chunkSize` is defined, `default` and `max` must be multiples of `chunkSize`, and `min`, `max`, and `min + chunkSize` must each be less than the device's total capacity.
2. **Rounding & Default Consumption (`ResourceClaim`)**:
   - Requested capacity is rounded up to the nearest valid amount allowed by `RequestPolicy` and recorded in `ResourceClaimStatus.Allocation.Devices[].ConsumedCapacity`.
   - If a claim omits a capacity request, consumed capacity defaults to the `RequestPolicy` default value, the full device capacity (if no policy default applies), or none for unlimited usage.
   - For non-consumable capacities, a requested capacity behaves as a `>=` filter.
3. **Per-Allocation Share Identity (`ShareID`)**:
   - Each allocation on a shared device receives a unique UID in `ShareID`, enabling independent accounting across concurrent allocations and compatibility with `DRAPrioritizedList` subrequests.
   - When `DRAResourceClaimDeviceStatus` (KEP-4817) is also enabled, the `(driver, pool, device, shareID)` tuple forms a 1-to-1 key between `Status.Devices` and `Status.Allocation.Devices`.
   - Legacy dedicated allocations without a `ShareID` remain tracked in the allocated list so the scheduler prevents concurrent sharing of an already dedicated device.

## 3. Primary References

- Kubernetes Enhancements KEP-5075 Spec: https://github.com/kubernetes/enhancements/blob/master/keps/sig-scheduling/5075-dra-consumable-capacity/README.md
- Kubernetes Enhancements Issue #5075: https://github.com/kubernetes/enhancements/issues/5075
- Kubernetes v1.34 Feature Blog (2025-09-18): https://kubernetes.io/blog/2025/09/18/kubernetes-v1-34-dra-consumable-capacity/
