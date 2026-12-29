# Kubernetes Pod Priority and Preemption

Refs #21513, #18437, #20785

## Primary Sources

- [Kubernetes Documentation: Pod Priority and Preemption](https://kubernetes.io/docs/concepts/scheduling-eviction/pod-priority-preemption/)
- [Kubernetes API Reference: PriorityClass (`scheduling.k8s.io/v1`)](https://kubernetes.io/docs/reference/kubernetes-api/scheduling/priority-class-v1/)

## PriorityClass Objects (`scheduling.k8s.io/v1`)

`PriorityClass` is a cluster-scoped API object mapping a DNS-subdomain name (cannot start with `system-`) to a 32-bit integer `value` (`<= 1,000,000,000` for user-defined classes; higher integer = higher priority).

- **Built-in system classes**: Kubernetes ships with `system-cluster-critical` (`2000000000`) and `system-node-critical` (`2000001000`) to protect core cluster and node components.
- **`globalDefault`**: Optional boolean marking a `PriorityClass` as the default for Pods that omit `spec.priorityClassName`. Only one `PriorityClass` should set `globalDefault: true` (if multiple exist, the smallest `value` wins). If none is set, Pods without `priorityClassName` receive priority `0`. Changing `globalDefault` affects only newly created Pods, not existing running Pods.
- **Admission resolution**: The priority admission controller resolves `spec.priorityClassName` into an integer `spec.priority` on Pod creation; referencing a nonexistent `PriorityClass` rejects the Pod. `priorityClassName` cannot be edited on an already-created Pod.

## Preemption Mechanics & `preemptionPolicy`

When a pending Pod cannot fit on any Node, `kube-scheduler` evaluates preemption:

- Only lower-priority victim Pods can be preempted; equal- or higher-priority Pods are never evicted for a lower-priority preemptor.
- Preemption removes only as many lower-priority Pods as needed to make the pending Pod schedulable; if evicting all lower-priority Pods on a Node still would not satisfy the pending Pod's constraints, that Node is not selected for preemption.
- **`preemptionPolicy`**:
  - `PreemptLowerPriority` (default): allows the Pod to preempt lower-priority Pods.
  - `Never`: places the Pod ahead of lower-priority Pods in the scheduling queue so it runs first once resources naturally free up, without evicting running workloads.

## Multi-Tenant Safety & Operational Guardrails

- **Abuse prevention**: In multi-tenant clusters, restrict high-priority `PriorityClass` consumption with `ResourceQuota` so untrusted users cannot evict critical workloads.
- **Version-skew note**: When using `InPlacePodVerticalScalingSchedulerPreemption`, keep the feature gate aligned between `kube-scheduler` and `kubelet` to avoid deferred-resize stalls or bypassed node-local preemption.
