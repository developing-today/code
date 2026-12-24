# Research Supplement: Kubernetes v1.37 -- Scheduler Preemption for In-Place Pod Resize

- **Batch**: `21513-b436` (`code-producer-seat`)
- **Track / Cells**: Track F (`F577-F579`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://kubernetes.io/blog/2026/09/10/kubernetes-v1-37-scheduler-preemption-for-in-place-pod-resize-alpha/ (Kubernetes v1.37, September 2026)

## 1. Purpose and Scope

In-place pod vertical scaling lets workloads request additional CPU or memory via the `--subresource resize` API without recreating the Pod. On a fully utilized node, however, a higher-priority Pod's scale-up request previously remained `Deferred` indefinitely until capacity freed up organically. Kubernetes v1.37 introduces the Alpha feature gate **`InPlacePodVerticalScalingSchedulerPreemption`** so `kube-scheduler` can actively preempt lower-priority Pods on the same node to unblock pending high-priority in-place resizes.

## 2. Mechanism and Scheduling Lifecycle

1. **Deferred Resize Interception**: When `InPlacePodVerticalScalingSchedulerPreemption` is enabled, the scheduler watches already-bound Pods carrying the `Deferred` resize condition and keeps them in active scheduling evaluation specifically for preemption.
2. **Priority-Based Victim Selection**: Using standard `PriorityClass` ordering, the scheduler identifies lower-priority Pods on the same node whose eviction frees enough allocatable headroom to satisfy the requested resource delta (for example, a high-priority Pod requesting `+2` CPU on an 8-CPU node with only `1` CPU free preempts a lower-priority Pod holding `3` CPU).
3. **Actuation Tracking**: The scheduler emits a `Preempted` event on the victim Pod and continuously tracks the resizing Pod until the kubelet completes in-place resize actuation.

## 3. Operational and Engineering Notes

- **Feature Gate Status**: Alpha in Kubernetes v1.37 (disabled by default; enable via `featureGates: { InPlacePodVerticalScalingSchedulerPreemption: true }` on control plane components).
- **PodDisruptionBudget and Priority Hygiene**: Because in-place resize requests can now trigger node-local evictions, clusters enabling this gate should enforce clear `PriorityClass` tiers and `PodDisruptionBudget` policies on lower-priority workloads.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm Kubernetes v1.37 blog URL resolves and verify feature gate name and `Deferred` resize preemption behavior.
