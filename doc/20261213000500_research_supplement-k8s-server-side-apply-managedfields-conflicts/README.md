# Track F Supplement (F109-F111): Kubernetes Server-Side Apply (SSA) -- managedFields, Ownership & Conflicts

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Kubernetes, Containers, Scheduling & Runtime) -- `F109`, `F110`, `F111`
- **Created**: 2026-12-13T00:05:00Z

## 1. Scope & Motivation

Traditional Client-Side Apply (`kubectl apply`) computes strategic merge patches
on the client using the `kubectl.kubernetes.io/last-applied-configuration`
annotation, which suffers from annotation size limits (256 KiB), stale diffs,
and silent overwrites when multiple controllers (such as HPA, CNI plugins, or
GitOps reconcilers) mutate the same object. Kubernetes Server-Side Apply (SSA)
moves patch calculation and per-field ownership tracking into the API server
via `metadata.managedFields`.

## 2. `metadata.managedFields` & Field Manager Identity (`F109`)

| Concept             | Behavior in Server-Side Apply                                                                                                 |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| **`managedFields`** | Server-maintained `ManagedFieldsEntry` array mapping each `(manager, operation, apiVersion)` workflow to its owned field tree |
| **`operation`**     | Recorded as `Apply` for SSA `PATCH` requests and `Update` for non-SSA updates/patches                                         |
| **`fieldManager`**  | Explicit query parameter identifying the controller or CLI actor; non-SSA updates infer a manager from `User-Agent`           |
| **Inspection**      | Omitted by default in `kubectl get`; pass `kubectl get ... --show-managed-fields -o yaml` to audit ownership                  |

- **Server-Owned Metadata**: Operators and controllers should treat
  `metadata.managedFields` as server-managed bookkeeping and avoid editing it
  manually unless recovering from a corrupted manager state.

## 3. Conflict Detection & Resolution Strategies (`F110`)

When an SSA `PATCH` proposes a **different value** for a field currently owned
by another `fieldManager`, the API server rejects the request as a conflict
instead of silently clobbering the other actor's state. Callers have three
principled resolutions:

1. **Yield / Drop the Field**: Omit fields owned by another controller (e.g.,
   `spec.replicas` owned by HPA, or `status.podIPs` owned by the CNI) from the
   applied intent so both managers coexist cleanly.
2. **Adopt Value (Shared Ownership)**: If the applier sends the exact same
   value as the current owner, SSA grants shared ownership without error.
3. **Force Override (`force=true`)**: Passing `force=true` (or
   `--force-conflicts` in `kubectl apply --server-side`) takes sole ownership
   of the conflicting field. Controllers typically force-apply only fields they
   authoritatively own, while allowing a distinct `fieldManager` (such as an
   emergency `admin-override` actor) to take temporary control without silent
   reversion.

## 4. Client-Side Apply Migration & GitOps Hygiene (`F111`)

- **Minimal Intent Payloads**: Under SSA, sending a full read-modify-write
  object (including defaulted or status fields) accidentally claims ownership
  of unrelated fields; always send **only** the minimal fields your controller
  or GitOps manifest intends to own.
- **GitOps Enablement**: Tools such as Argo CD (`ServerSideApply=true`) and
  Kluctl use SSA to eliminate `last-applied-configuration` annotation bloat on
  large CRDs and resolve field-level conflicts deterministically.

## 5. Primary References

- Kubernetes API Reference -- `ObjectMeta` (`managedFields`):
  https://kubernetes.io/docs/reference/kubernetes-api/definitions/object-meta-v1-meta/
- Kubernetes Blog -- _Live and let live with Kluctl and Server Side Apply_:
  https://kubernetes.io/blog/2022/11/04/live-and-let-live-with-kluctl-and-ssa/
