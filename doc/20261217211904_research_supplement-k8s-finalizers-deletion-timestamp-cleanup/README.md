# Kubernetes Finalizers: DeletionTimestamp, Terminating State, and Controller Cleanup

- **Track / Cells**: Track F (`F418`-`F420`)
- **Batch**: `21513-b316` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://kubernetes.io/docs/concepts/overview/working-with-objects/finalizers/>
- **Companion Source**: <https://kubernetes.io/docs/concepts/architecture/garbage-collection/>

## 1. Purpose and Declarative Key Model

Finalizers are namespaced string keys stored in an object's `metadata.finalizers` list that alert Kubernetes controllers to perform asynchronous pre-delete cleanup (such as releasing external cloud resources, draining dependent objects, or preventing active storage teardown) before the API server removes the object from etcd:

- **Keys, not executable code**: Finalizers do not embed code; they act as coordination tokens similar to annotations that controllers watch.
- **Naming enforcement**: Built-in Kubernetes controllers use reserved keys (such as `kubernetes.io/pv-protection`), while all custom finalizers MUST use publicly qualified domain-prefixed names (for example, `example.com/finalizer-name`). The API server rejects writes containing unqualified custom finalizer names.

## 2. Deletion State Machine and Immutability Rules

When a client issues `DELETE` against an object whose `metadata.finalizers` list is non-empty, the API server does not immediately erase the object:

1. **Mark for deletion**: Sets `metadata.deletionTimestamp` to the deletion request time and transitions the object into a `Terminating` (pending-deletion) state.
2. **Return HTTP `202 Accepted`**: Signals that deletion has been accepted and is awaiting finalizer clearance.
3. **Restrict mutations on pending deletion**: Once `metadata.deletionTimestamp` is set, the API server prohibits modifying `deletionTimestamp` and prohibits adding new entries to `metadata.finalizers` (only removing existing entries is allowed).
4. **No resurrection**: An object pending deletion cannot be resurrected; recreating the resource requires completing deletion and creating a new object.
5. **Final removal**: Controllers observe the non-null `deletionTimestamp`, execute cleanup idempotently, and patch `metadata.finalizers` to remove their key. Once `metadata.finalizers` becomes empty, the API server deletes the object from storage.

## 3. Interaction with Garbage Collection and Operational Hazards

- **Owner references and cascading deletion**: Finalizers coordinate with `metadata.ownerReferences` to implement foreground and background garbage collection (`foregroundDeletion`, `orphan`).
- **Stuck `Terminating` objects**: If a controller owning a finalizer is down, uninstalled, or blocked on a dependent resource, the object remains stuck in `Terminating` indefinitely. Force-removing a finalizer via API patch should only be performed after verifying the underlying external or dependent resource cleanup has already been handled.

## 4. Relevance to Spec-Gen and Controller Reconciliation

Controller state-machine specifications should explicitly test:

- Adding a custom qualified finalizer during creation/reconciliation (before external side effects), rejecting unqualified names.
- Idempotent cleanup when `metadata.deletionTimestamp != nil`, followed by removing only the controller's own finalizer key without clobbering sibling finalizers.
- API rejection of adding new finalizers or mutating `deletionTimestamp` after deletion begins.
