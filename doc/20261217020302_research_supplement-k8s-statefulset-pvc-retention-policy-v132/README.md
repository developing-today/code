# Research Supplement: Kubernetes `StatefulSet` `persistentVolumeClaimRetentionPolicy` (GA v1.32)

- **Batch**: `21513-b278`
- **Track / Cells**: Track F (`F367`-`F369`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Feature State and Lifecycle Problem

Historically, Kubernetes `StatefulSet` controllers never deleted `PersistentVolumeClaim` (PVC) objects created from `volumeClaimTemplates` when a `StatefulSet` was scaled down or deleted, requiring manual cleanup to prevent orphaned cloud storage billing and quota leaks.

The `spec.persistentVolumeClaimRetentionPolicy` field (backed by `StatefulSetAutoDeletePVC`, **Stable/GA in Kubernetes v1.32**, enabled by default) gives workload authors declarative control over automatic PVC deletion via owner references.

## 2. Policy Fields and Semantics

| Field         | Trigger Event                           | `Retain` (Default)                                                                 | `Delete`                                                                                                |
| ------------- | --------------------------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `whenDeleted` | Deletion of the `StatefulSet` object    | PVCs created from `volumeClaimTemplates` are preserved untouched.                  | All PVCs created from `volumeClaimTemplates` are deleted after their corresponding Pods are deleted.    |
| `whenScaled`  | Replica scale-down of the `StatefulSet` | PVCs for scaled-down ordinal replicas remain bound and reusable if scaled back up. | Only PVCs for scaled-down ordinal replicas are deleted, after their corresponding Pods have terminated. |

### Example Manifest Snippet

```yaml
apiVersion: apps/v1
kind: StatefulSet
spec:
  persistentVolumeClaimRetentionPolicy:
    whenDeleted: Retain
    whenScaled: Delete
```

## 3. Scope Boundaries and Operational Caveats

- **Only Deletion and Scale-Down**: Retention policies apply **only** when Pods are removed due to `StatefulSet` deletion or replica scale-down. Routine Pod restarts, node drains, or `RollingUpdate` recreations do **not** trigger PVC deletion.
- **Controller Availability**: Because owner references on PVCs are reconciled by the `StatefulSet` controller, operators modifying retention policies should ensure the controller is healthy and has verified owner references before deleting Pods or scaling down.
- **Database Safety Pattern**: For stateful databases with replicated storage (where shrinking a cluster decommissions the node), pairing `whenDeleted: Retain` (protecting against accidental `kubectl delete statefulset`) with `whenScaled: Delete` (reclaiming storage on intentional scale-down) is a common production pattern.

## 4. Primary Sources

- [Kubernetes v1.32 Documentation: StatefulSets (PersistentVolumeClaim Retention)](https://v1-32.docs.kubernetes.io/docs/concepts/workloads/controllers/statefulset/)
