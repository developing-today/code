# Kubernetes ReplicaSet: Selector Acquisition, Scaling, and Pod Deletion Cost

- **Batch**: `21513-b310` (`Track F`, cells `F409`-`F411`)
- **Primary Source**: https://kubernetes.io/docs/concepts/workloads/controllers/replicaset/
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Purpose and Control Loop Semantics

A Kubernetes `ReplicaSet` maintains a stable set of identical replica Pods running at any given time. Rather than directly managing container restarts on a node -- which remains delegated to the node-level Kubelet -- a `ReplicaSet` acts as a cluster-wide Pod supervisor across nodes. In typical production deployments, users declare a `Deployment` that manages underlying `ReplicaSet` objects automatically to support declarative rollouts and rollbacks.

A `ReplicaSet` manifest requires `apiVersion`, `kind: ReplicaSet`, `metadata`, and `.spec`. Because `.metadata.name` is used as the prefix for generated Pod names, it must be a valid DNS subdomain value, and Kubernetes recommends adhering to the stricter DNS label rules to avoid unexpected Pod hostname behavior.

## 2. Selector Matching, Pod Acquisition, and Isolation

Unlike the legacy `ReplicationController`, a `ReplicaSet` supports set-based label selector requirements in addition to equality-based selectors.

- **Pod Acquisition**: A `ReplicaSet` identifies candidate Pods via `.spec.selector`. If an existing Pod has no `OwnerReference` (or its `OwnerReference` is not a Controller) and its labels match the selector, the `ReplicaSet` immediately acquires ownership of that Pod.
- **Template vs. Selector Isolation**: When multiple `ReplicaSet` objects use non-overlapping `.spec.selector` and `.spec.template.metadata.labels` values, each controller ignores Pods created by the others.
- **Orphaning and Adoption**: If an existing `ReplicaSet` is deleted without deleting its Pods (orphaning) and a new `ReplicaSet` is created with the same `.spec.selector`, the replacement `ReplicaSet` adopts the existing Pods.
- **Isolating Pods for Debugging**: Operators can detach a specific Pod from a `ReplicaSet` by changing its labels so it no longer matches `.spec.selector`. The controller then creates a replacement Pod to restore `.spec.replicas`, leaving the relabeled Pod available for debugging or data recovery.

## 3. Scaling, Terminating Replicas, and Scale-Down Ranking

The desired replica count is controlled by `.spec.replicas`, which defaults to `1` when omitted. Updating `.spec.replicas` scales the workload up or down, and a `ReplicaSet` can also serve as a target for a `HorizontalPodAutoscaler` (HPA). Pods currently in termination are reflected in `.status.terminatingReplicas`.

When scaling down, the `ReplicaSet` controller orders Pods for deletion using a deterministic ranking hierarchy:

1. **Pod Deletion Cost (`controller.kubernetes.io/pod-deletion-cost`)**: Pods with a lower deletion cost are preferred for deletion before Pods with a higher deletion cost. The implicit default for Pods without the annotation is `0`; negative integers are permitted, while invalid values are rejected by the API server. This beta feature is enabled by default and gated by `PodDeletionCost` on `kube-apiserver` and `kube-controller-manager`.
2. **Node Spread Concentration**: Pods scheduled on nodes hosting more replicas of the `ReplicaSet` are deleted before Pods on nodes hosting fewer replicas.
3. **Creation Time Bucketing**: When creation times differ, more recently created Pods are preferred for deletion before older Pods, with creation timestamps bucketed on an integer logarithmic scale.

## 4. Operational Invariants for Spec-Gen Tooling

- Always ensure `.spec.template.metadata.labels` satisfies `.spec.selector`; mismatches prevent reconciliation or cause runaway Pod creation.
- Prefer `ReplicaSet` (usually via `Deployment`) over `ReplicationController` whenever set-based selectors (`In`, `NotIn`, `Exists`, `DoesNotExist`) are required.
- When designing graceful scale-down hooks, validate `controller.kubernetes.io/pod-deletion-cost` values as signed 32-bit integers before patching Pod annotations so the API server does not reject updates.
