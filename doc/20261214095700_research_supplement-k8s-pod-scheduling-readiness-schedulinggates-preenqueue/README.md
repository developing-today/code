# Research Supplement: Kubernetes Pod Scheduling Readiness & `spec.schedulingGates`

- **Batch**: `21513-b152` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F199`-`F201`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Kubernetes [Pod Scheduling Readiness](https://kubernetes.io/docs/concepts/scheduling-eviction/pod-scheduling-readiness/) concept guide and [Pod v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/), covering `spec.schedulingGates` lifecycle rules, `PreEnqueue` scheduler integration, Cluster Autoscaler interaction, observability, and mutable scheduling directives.

## 2. Lifecycle Rules and `PreEnqueue` Enforcement (`F199`)

Pod Scheduling Readiness graduated to **Stable in Kubernetes v1.30** (alpha v1.26, beta v1.27):

- **Creation-only initialization**: `.spec.schedulingGates` is an opaque list of `{name: string}` entries that can only be populated when a Pod is created (either directly in the submitted manifest or injected by a mutating admission webhook).
- **Removal-only mutation**: After Pod creation, controllers may remove individual scheduling gates in any order, but **adding** a new scheduling gate is disallowed by API validation.
- **`SchedulingGated` state**: While `.spec.schedulingGates` is non-empty, `kube-scheduler` holds the Pod out of the active scheduling queue via the `PreEnqueue` scheduler framework plugin, and `kubectl get pod` reports status `SchedulingGated`.
- **Cluster Autoscaler benefit**: Because gated Pods are not marked unschedulable, Cluster Autoscaler ignores them and avoids provisioning unneeded nodes while external prerequisites (such as quota approval or gang-scheduling cohorts) are still pending.

## 3. Observability and External Quota Controllers (`F200`)

- **Queue metric separation**: `kube-scheduler` exposes `scheduler_pending_pods{queue="gated"}` to distinguish Pods explicitly waiting on external scheduling gates from Pods that attempted scheduling and landed in `unschedulable` or `backoff`.
- **Dynamic quota pattern**: Unlike built-in `ResourceQuota` (which rejects Pod creation synchronously at admission), an external quota manager can attach a domain-prefixed gate (such as `example.com/quota-check`) via a mutating webhook, queue the Pod in `SchedulingGated`, and strip the gate once capacity is reserved.

## 4. Tightening-Only Mutable Scheduling Directives (`F201`)

While a Pod is gated, external controllers may refine its placement directives, but API validation strictly enforces **tightening-only** updates (the updated Pod may only match a subset of previously eligible nodes):

- **`.spec.nodeSelector`**: Only additions are allowed (or setting it when absent).
- **`.spec.affinity.nodeAffinity`**: If `nil`, any value may be set. If `requiredDuringSchedulingIgnoredDuringExecution.nodeSelectorTerms` is non-empty, only additions of `NodeSelectorRequirements` to `matchExpressions` or `fieldExpressions` are allowed (existing expressions cannot be modified, because terms are ORed while expressions within a term are ANDed).
- **`preferredDuringSchedulingIgnoredDuringExecution`**: All updates are allowed because preferred terms are soft weights rather than authoritative constraints.

## 5. Actionable Engineering & Lint Takeaways

1. **Use domain-qualified gate names (e.g., `org.example/quota-check`)**: Prevent collisions when multiple controllers or mutating webhooks attach independent gates to the same Pod.
2. **Monitor `scheduler_pending_pods{queue="gated"}` separately from `unschedulable`**: Alert on stuck external gate controllers without confusing them with cluster capacity exhaustion.
3. **Never design controllers that re-add a gate after removal**: Because `spec.schedulingGates` is strictly monotonic-removal after creation, any re-gating workflow must reject or recreate the Pod.

## 6. References

- [Kubernetes Docs: Pod Scheduling Readiness](https://kubernetes.io/docs/concepts/scheduling-eviction/pod-scheduling-readiness/)
- [Kubernetes API Reference: Pod v1](https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/)
