# Research Supplement: Kubernetes KEP-1790 -- Recover from Volume Expansion Failure

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track F (`F697-F699`)
- **Primary Standard**: Kubernetes Enhancement Proposal KEP-1790 (_Allow users to recover from volume expansion failure_), Feature Gate `RecoverVolumeExpansionFailure` (Alpha v1.23, Beta v1.32, GA v1.34)
- **Related Standards**: CSI `ControllerExpandVolume` / `NodeExpandVolume` RPCs, Kubernetes `PersistentVolumeClaim` API
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

Before KEP-1790, `PersistentVolumeClaim.spec.resources.requests.storage` was monotonically non-decreasing: if a user requested an invalid or unsupported expansion (e.g., exceeding storage backend capacity or quota limits), the PVC remained permanently stuck in a failing expansion retry loop because Kubernetes API validation rejected any edit lowering `spec.resources.requests.storage`. KEP-1790 enables users to cancel a failed expansion by lowering `spec.resources.requests.storage` back down to a value greater than or equal to `status.capacity.storage` (provided the underlying storage provider has not already allocated the larger size).

## 2. API Additions on `PersistentVolumeClaimStatus`

| Field                              | Type                                   | Semantics                                                                                                                    |
| :--------------------------------- | :------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------- |
| `status.allocatedResources`        | `ResourceList`                         | Tracks the last storage size **successfully allocated** by the CSI controller (`ControllerExpandVolume`) or in-tree resizer. |
| `status.allocatedResourceStatuses` | `map[ResourceName]ClaimResourceStatus` | Per-resource fine-grained expansion state replacing coarse-only PVC conditions for retry control.                            |

### 2.1 `ClaimResourceStatus` Values

- `ControllerResizeInProgress` -- Controller expansion has been initiated and is in flight.
- `ControllerResizeInfeasible` -- Controller expansion failed with a **terminal / infeasible** CSI error (`INVALID_ARGUMENT`, `OUT_OF_RANGE`, `FAILED_PRECONDITION`). The resizer stops automatic retries until the user modifies `spec.resources.requests.storage`.
- `NodeResizePending` -- Controller expansion succeeded (`status.allocatedResources` updated); waiting for kubelet `NodeExpandVolume`.
- `NodeResizeInProgress` -- Kubelet is actively resizing the filesystem.
- `NodeResizeInfeasible` -- Kubelet filesystem expansion encountered an infeasible error.

## 3. Validation and Recovery State Machine

1. **Lowering `spec.resources.requests.storage`**: API server validation allows reducing `spec.resources.requests.storage` ONLY when the new value is `>= status.capacity.storage` (preventing data-destructive volume shrinking).
2. **Infeasible Controller Failure Recovery**:
   - User expands PVC from `10Gi` to `1000Ti` -> `external-resizer` calls `ControllerExpandVolume` -> backend returns `OUT_OF_RANGE`.
   - `external-resizer` records `allocatedResourceStatuses["storage"] = ControllerResizeInfeasible` and leaves `allocatedResources["storage"] = 10Gi`.
   - User patches `spec.resources.requests.storage` down to `20Gi` (or back to `10Gi`).
   - Because `spec.resources.requests.storage <= status.allocatedResources["storage"]` (if set back to `10Gi`), the resizer clears the failed condition and marks expansion complete; if set to `20Gi`, the resizer retries `ControllerExpandVolume` with `20Gi`.
3. **In-Flight / Uncertain Allocation Guard**: If `ControllerExpandVolume` fails with an uncertain/retriable error (`DEADLINE_EXCEEDED`, `UNAVAILABLE`), `allocatedResources` may still reflect the pending higher value until the controller confirms actual backend capacity, preventing race conditions where a smaller request is silently ignored while the backend expands to the larger size.

## 4. ResourceQuota Interaction

- `ResourceQuota` for storage evaluates `max(spec.resources.requests.storage, status.allocatedResources.storage)` when computing PVC storage consumption so users cannot bypass storage quotas by requesting a large expansion, having the backend allocate it, and immediately lowering `spec.resources.requests.storage` before `status.capacity` catches up.

## 5. Implementation & Audit Checklist for Spec-Gen

- Enforce `new_spec_storage >= pvc.status.capacity["storage"]` on PVC updates; never permit shrinking below realized capacity.
- Distinguish terminal CSI errors (`InvalidArgument`, `OutOfRange`, `FailedPrecondition` -> `ControllerResizeInfeasible`) from transient errors (`DeadlineExceeded`, `Unavailable` -> backoff retry).
- Ensure quota accounting uses `max(spec.requests.storage, status.allocatedResources.storage)`.
- Verify `external-resizer` clears `ControllerResizeInfeasible` and re-evaluates expansion whenever `spec.resources.requests.storage` changes.
