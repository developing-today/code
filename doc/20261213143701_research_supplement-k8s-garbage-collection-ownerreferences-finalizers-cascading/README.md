# Research Supplement: Kubernetes Garbage Collection -- `ownerReferences`, `finalizers` & Cascading Deletion

- **Batch**: `21513-b114` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F148`-`F150`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes object ownership, finalizer-gated deletion, and cascading deletion modes from [Garbage Collection -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/architecture/garbage-collection/) and [Owners and Dependents -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/overview/working-with-objects/owners-dependents/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `ownerReferences` & Scope Constraints

- **Ownership Graph**: Dependent objects reference their owner via `metadata.ownerReferences` (distinct from label selectors).
- **Cross-Namespace Disallowed**: Namespaced dependents MAY reference a namespaced owner in the **same namespace** or a cluster-scoped owner. A cross-namespace `ownerReference` is treated as absent, making the dependent eligible for immediate garbage collection once all valid owners are absent.
- **Cluster-Scoped Dependents**: Cluster-scoped dependents MAY only reference cluster-scoped owners. Since Kubernetes v1.20+, a cluster-scoped dependent pointing to a namespaced kind is treated as having an unresolvable owner reference (blocking GC) and emits a warning Event with reason `OwnerRefInvalidNamespace`.

### 2.2 Cascading Deletion Modes & `finalizers`

- **Background Cascading Deletion (Default)**: The API server deletes the owner object immediately, and the garbage collector controller asynchronously deletes dependent objects in the background.
- **Foreground Cascading Deletion (`--cascade=foreground`)**: The API server sets `metadata.deletionTimestamp` and adds the `foregroundDeletion` finalizer to the owner. The owner remains visible in the API until the garbage collector finishes deleting all dependents with `ownerReferences[].blockOwnerDeletion=true`, then removes the finalizer so the owner is removed.
- **Orphan Deletion (`--cascade=orphan`)**: Adds the `orphan` finalizer so the garbage collector strips the owner from dependents' `ownerReferences` before removing the owner, leaving dependents running.
- **Custom Finalizers**: Any controller can add a finalizer key to `metadata.finalizers` to prevent API removal until external cleanup completes, then remove its key so deletion finishes.

## 3. Architecture & Operational Guardrails

| Hazard                                                   | Root Cause                                                                                                   | Guardrail                                                                                                                                        |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| Silent deletion or stuck GC of cross-namespace resources | Setting `ownerReferences` across namespaces or from a cluster-scoped object to a namespaced owner            | Never use cross-namespace `ownerReferences`; monitor `OwnerRefInvalidNamespace` events and use controller finalizers for cross-namespace cleanup |
| Objects stuck permanently in `Terminating` state         | Controller managing a custom `metadata.finalizers` entry is removed or crashed before clearing its finalizer | Ensure finalizer controllers are HA and idempotent; avoid adding finalizers without an active reconciliation loop                                |
| Premature parent recreation colliding with live children | Relying on default `Background` deletion when children hold exclusive external resources                     | Use `Foreground` cascading deletion with `blockOwnerDeletion: true` when children must terminate before the owner disappears                     |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Garbage Collection -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/architecture/garbage-collection/)
- [Owners and Dependents -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/overview/working-with-objects/owners-dependents/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent deletion or stuck GC of cross-namespace resources | Setting `ownerReferences` across namespaces or from a cluster-scoped object to a namespaced owner | Never use cross-namespace `ownerReferences`; monitor `OwnerRefInvalidNamespace` events and use controller finalizers for cross-namespace cleanup |
  | Objects stuck permanently in `Terminating` state | Controller managing a custom `metadata.finalizers` entry is removed or crashed before clearing its finalizer | Ensure finalizer controllers are HA and idempotent; avoid adding finalizers without an active reconciliation loop |
  | Premature parent recreation colliding with live children | Relying on default `Background` deletion when children hold exclusive external resources | Use `Foreground` cascading deletion with `blockOwnerDeletion: true` when children must terminate before the owner disappears |
