# Kubernetes Pod Scheduling Readiness (`spec.schedulingGates`)

- **Track / Cells**: Track F (`F448`, `F449`, `F450`)
- **Primary Sources**:
  - Kubernetes Concepts, _Pod Scheduling Readiness_ (Stable since Kubernetes v1.30): https://kubernetes.io/docs/concepts/scheduling-eviction/pod-scheduling-readiness/
  - Kubernetes API Reference, _Pod v1_ (`spec.schedulingGates`): https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/

## Mechanism & Lifecycle

By default, `kube-scheduler` immediately tries to place every newly created Pod. When a Pod depends on external preconditions (such as dynamic quota admission, gang/batch readiness, or external resource provisioning), repeated failed scheduling cycles waste scheduler CPU and trigger spurious Cluster Autoscaler scale-ups. **`spec.schedulingGates`** provides a native, Finalizer-like mechanism to hold a Pod out of active scheduling until external controllers signal readiness.

### 1. Gate Semantics & Mutation Rules

- **Creation-only insertion**: `spec.schedulingGates` is an opaque list of `{ name: <string> }` entries that can be populated **only at Pod creation time** (directly in the Pod manifest or by a mutating admission webhook). Adding new gates after creation is disallowed.
- **Arbitrary-order removal**: External controllers remove their own gate entries in any order. While the list is non-empty, `kubectl get pod` reports status **`SchedulingGated`**, and the scheduler's `PreEnqueue` plugin keeps the Pod out of the active scheduling queue.
- **Scheduling activation**: Only when `spec.schedulingGates` becomes completely empty does `kube-scheduler` enqueue the Pod for normal Filter/Score placement.

### 2. Mutable Scheduling Directives While Gated

While a Pod remains gated, controllers may **tighten** (never loosen) its placement constraints so it can only match a subset of previously eligible nodes:

- `spec.nodeSelector`: New key-value pairs may be added (or the map set if absent).
- `spec.affinity.nodeAffinity`: If nil, any node affinity may be set; if `requiredDuringSchedulingIgnoredDuringExecution.nodeSelectorTerms` is non-empty, controllers may only append `matchExpressions` / `fieldExpressions` (ANDed within terms) and may not modify existing expressions.
- `preferredDuringSchedulingIgnoredDuringExecution`: Arbitrary updates are permitted because preferred terms are soft hints rather than hard policy constraints.

### 3. Observability & Operational Use Cases

- **Metric**: `scheduler_pending_pods{queue="gated"}` separates intentionally gated Pods from unschedulable Pods in the backoff/unschedulable queues.
- **Primary use cases**: External dynamic quota managers (queuing Pods instead of rejecting creation like `ResourceQuota`), gang/all-or-nothing batch schedulers, and multi-cluster placement controllers.
  - Kubernetes Concepts, *Pod Scheduling Readiness* (Stable since Kubernetes v1.30): https://kubernetes.io/docs/concepts/scheduling-eviction/pod-scheduling-readiness/
  - Kubernetes API Reference, *Pod v1* (`spec.schedulingGates`): https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/
