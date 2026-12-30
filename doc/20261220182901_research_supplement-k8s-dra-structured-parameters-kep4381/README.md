# Research Supplement: Kubernetes KEP-4381 -- Dynamic Resource Allocation with Structured Parameters

- **Batch / Seat**: `21513-b454` (`code-producer-seat`)
- **Cells**: `F601-F603` (Track F -- Kubernetes Enhancements & Scheduling)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [KEP-4381: Dynamic Resource Allocation with Structured Parameters](https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/4381-dra-structured-parameters/README.md) (Kubernetes SIG Node; see also [kubernetes.dev KEP-4381](https://www.kubernetes.dev/resources/keps/4381/))

## 1. Architectural Shift: In-Scheduler Allocation

KEP-4381 replaces driver-side external resource controllers with a structured-parameter model so `kube-scheduler` (and Cluster Autoscaler) can evaluate and allocate specialized devices (GPUs, FPGAs, accelerators) directly without calling out to vendor controllers during scheduling:

1. **`ResourceSlice`**: DRA drivers publish available node-local (or cluster) devices and their typed attributes/capacities as `ResourceSlice` objects in the API server.
2. **`DeviceClass`**: Cluster administrators define reusable device classes and default parameters.
3. **`ResourceClaim` / `ResourceClaimTemplate`**: Users declare how many devices are required and express matching constraints (via CEL selectors over device attributes and capacities). `ResourceClaim.spec` is immutable once created.

## 2. Claim State Machine & Failure Handling

The entire lifecycle of a `ResourceClaim` is derived from `claim.status`:

- **Allocated**: `claim.status.allocation` is non-nil (`AllocationResult` written by the scheduler alongside its in-memory availability update).
- **In Use**: `claim.status.reservedFor` lists one or more consumers (typically Pods); deallocation is prohibited while `reservedFor` is non-empty, even if `claim.deletionTimestamp` is set.
- **Persistent Claims**: User-created `ResourceClaim` objects can outlive individual pods and be reused across pods when device initialization is expensive.
- **Stale-Slice Race Mitigation**: If a driver removes a device after the scheduler allocates against an older `ResourceSlice`, the kubelet DRA plugin double-checks availability during `NodePrepareResource` and holds pod startup until the device returns.

## 3. Engineering Takeaways for `developing-today/code`

- Publish **structured capability inventories** (`ResourceSlice`) so central schedulers can filter and allocate without synchronous RPC fan-out to external plugins.
- Derive lifecycle state strictly from persisted status fields (`allocation`, `reservedFor`, `deletionTimestamp`) and verify availability again at execution time (`NodePrepareResource`) to tolerate stale snapshots.
