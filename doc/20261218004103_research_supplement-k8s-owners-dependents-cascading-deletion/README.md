# Research Supplement: Kubernetes Owners, Dependents, and Cascading Deletion

- **Track / Cells**: Track F (`F427`-`F429`)
- **Batch**: `21513-b323`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [Use Cascading Deletion in a Cluster - Kubernetes Documentation](https://kubernetes.io/docs/tasks/administer-cluster/use-cascading-deletion/)

## 1. Ownership Model (`metadata.ownerReferences`)

In Kubernetes, higher-level controllers (such as a `Deployment` managing a `ReplicaSet`, or a `ReplicaSet` managing `Pod` objects) express ownership through the `metadata.ownerReferences` list on each dependent object. Each entry identifies the owning object using:

- `apiVersion`, `kind`, `name`, and `uid` (the `uid` prevents accidental binding to a recreated object with the same name).
- `controller: true` (optional boolean indicating the managing controller reference).
- `blockOwnerDeletion: true` (optional boolean instructing the garbage collector to block removal of the owner during foreground deletion until this dependent is deleted).

## 2. Namespace Scoping Invariants

Cross-namespace owner references are **disallowed by design** in Kubernetes:

- **Namespaced dependents** may only specify owners in the **same namespace**, or **cluster-scoped** owners.
- **Cluster-scoped dependents** may only specify **cluster-scoped** owners (never namespaced owners).

Violating these scoping rules can cause the garbage collector to treat the reference as unresolvable or trigger unintended cleanup behavior.

## 3. Cascading Deletion Propagation Policies

When deleting an owning object (for example via `kubectl delete <resource> <name> --cascade=<policy>` or the API `propagationPolicy` field), Kubernetes supports three modes:

| Policy                   | API / CLI Flag         | Owner Removal Timing                            | Dependent Handling                                                                                                                                                                                          |
| :----------------------- | :--------------------- | :---------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Background** (default) | `--cascade=background` | Immediate (API server deletes owner right away) | Garbage collector deletes dependents asynchronously in the background                                                                                                                                       |
| **Foreground**           | `--cascade=foreground` | Deferred until blocking dependents are gone     | Owner enters "deletion in progress" (`deletionTimestamp` set, `foregroundDeletion` added to `metadata.finalizers`); GC deletes all dependents with `blockOwnerDeletion: true` first, then removes the owner |
| **Orphan**               | `--cascade=orphan`     | Immediate                                       | Garbage collector leaves dependents untouched (orphaned)                                                                                                                                                    |

## 4. Operational and Controller Design Notes

1. **Foreground Visibility**: During `foreground` cascading deletion, the owner remains visible through the Kubernetes API with a non-null `metadata.deletionTimestamp` and the `foregroundDeletion` finalizer until all blocking dependents terminate.
2. **Safe Controller Upgrades**: Operators can delete a malfunctioning controller with `--cascade=orphan` to preserve running workload Pods while re-creating or repairing the controller.
3. **Finalizer Interactions**: If any blocking dependent has its own custom finalizer that is never cleared, a `foreground` deletion of the owner will remain stuck in "deletion in progress" until that dependent's finalizer is resolved.
   | Policy | API / CLI Flag | Owner Removal Timing | Dependent Handling |
   | :--- | :--- | :--- | :--- |
   | **Background** (default) | `--cascade=background` | Immediate (API server deletes owner right away) | Garbage collector deletes dependents asynchronously in the background |
   | **Foreground** | `--cascade=foreground` | Deferred until blocking dependents are gone | Owner enters "deletion in progress" (`deletionTimestamp` set, `foregroundDeletion` added to `metadata.finalizers`); GC deletes all dependents with `blockOwnerDeletion: true` first, then removes the owner |
   | **Orphan** | `--cascade=orphan` | Immediate | Garbage collector leaves dependents untouched (orphaned) |
