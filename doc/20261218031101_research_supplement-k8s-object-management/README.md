# Kubernetes Object Management: Imperative vs. Declarative Techniques

Refs #21513, #18437, #20785

## Primary Sources

- [Kubernetes Object Management](https://kubernetes.io/docs/concepts/overview/working-with-objects/object-management/)
- [Declarative Management of Kubernetes Objects Using Configuration Files](https://kubernetes.io/docs/tasks/manage-kubernetes-objects/declarative-config/)
- [Managing Kubernetes Objects Using Imperative Commands](https://kubernetes.io/docs/tasks/manage-kubernetes-objects/imperative-command/)

## Scope & Core Rule

`kubectl` supports three distinct techniques for creating, updating, and deleting Kubernetes objects:

1. **Imperative commands** -- operate directly on live objects via CLI arguments and flags (`kubectl run`, `kubectl create`, `kubectl expose`, `kubectl scale`, `kubectl annotate`, `kubectl label`, `kubectl edit`, `kubectl patch`, `kubectl delete`).
2. **Imperative object configuration** -- pass an explicit operation (`create`, `replace`, `delete`) together with one or more YAML or JSON files containing full object definitions.
3. **Declarative object configuration** -- pass files or directories to `kubectl apply -f <path>` (previewable with `kubectl diff -f <path>`); `kubectl` automatically detects per-object create, patch, and delete operations.

**Single-technique rule**: A Kubernetes object should be managed using only one technique at a time. Mixing techniques on the same object produces undefined behavior.

## Trade-Offs & Operational Mechanics

- **Imperative commands**: Fastest for one-off tasks and exploration, but leave no audit trail, no change-review workflow, no template for reuse, and no source of record beyond live cluster state.
- **Imperative object configuration**: Files can live in Git with review and audit trails, and behavior is straightforward to reason about. However, `kubectl replace` overwrites the entire live spec, dropping any changes made independently of the file (for example, `externalIPs` populated by the cluster on `LoadBalancer` Services), and it works best on individual files rather than whole directories.
- **Declarative object configuration (`kubectl apply`)**:
  - Uses the HTTP `PATCH` operation to write only observed differences rather than replacing the full object, retaining live changes written by other actors (such as HPA or `kubectl scale`).
  - Stores the last applied manifest in the `kubectl.kubernetes.io/last-applied-configuration` annotation so subsequent `kubectl apply` runs can set added/modified fields and clear fields removed from the configuration file.
  - Supports recursive directory processing (`-R`) and map/list strategic merges (using `patchMergeKey` on keyed lists, where order is not preserved).
  - Deletion is still recommended via explicit `kubectl delete -f <filename>` to avoid unintended pruning.

## Migration & Field Ownership Transitions

- **Imperative commands -> declarative**: Export live state (`kubectl get <kind>/<name> -o yaml > file.yaml`), optionally remove `status`, record the baseline annotation with `kubectl replace --save-config -f file.yaml`, then manage exclusively via `kubectl apply`.
- **Imperative object configuration -> declarative**: Run `kubectl replace --save-config -f file.yaml`, then switch exclusively to `kubectl apply`.
- **Releasing field ownership to an imperative writer**: Remove the field from both the local configuration file and the live `kubectl.kubernetes.io/last-applied-configuration` annotation.
- **Server-defaulted field gotcha**: Switching a Deployment's `strategy.type` from server-defaulted `RollingUpdate` to `Recreate` fails if server-defaulted `strategy.rollingUpdate` subfields remain uncleared.
