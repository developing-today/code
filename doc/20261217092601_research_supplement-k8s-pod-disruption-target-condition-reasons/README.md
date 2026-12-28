# Kubernetes Pod `DisruptionTarget` Condition and Disruption Reasons

- **Batch**: `21513-b292` (`Track F`, cells `F385`-`F387`)
- **References**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - https://kubernetes.io/docs/concepts/workloads/pods/pod-condition/ (Kubernetes Documentation -- Pod Conditions)
  - https://kubernetes.io/docs/concepts/workloads/pods/disruptions/ (Kubernetes Documentation -- Disruptions)

## 1. Purpose of `DisruptionTarget`

Kubernetes adds a dedicated `DisruptionTarget` condition (`status: "True"`) to a Pod's `status.conditions` list when the Pod is about to be terminated or deleted due to an external cluster disruption rather than an application fault.

Distinguishing infrastructure-driven disruptions from container failures lets controllers (such as `batch/v1` Jobs using `podFailurePolicy`) and observability pipelines separate retryable cluster interruptions (node drains, preemption, node pressure) from deterministic workload bugs (non-zero exit codes or OOMs caused by the container itself).

## 2. Standard `DisruptionTarget` Reason Values

When Kubernetes sets `type: DisruptionTarget` with `status: "True"`, the `reason` field identifies the specific control-plane or node component initiating termination:

| Reason                   | Triggering Component                                                       | Cause                                                                                      |
| :----------------------- | :------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------- |
| `PreemptionByScheduler`  | `kube-scheduler`                                                           | Pod is being preempted to make room for a higher-priority Pod                              |
| `DeletionByTaintManager` | Node lifecycle / Taint manager (`kube-controller-manager`)                 | Pod is being deleted due to a `NoExecute` taint on its Node that the Pod does not tolerate |
| `EvictionByEvictionAPI`  | API server Eviction subresource (`kubectl drain` / disruption controllers) | Pod was marked for eviction via the Eviction API                                           |
| `DeletionByPodGC`        | Pod Garbage Collector (`kube-controller-manager`)                          | Pod is bound to a Node object that no longer exists and is being cleaned up                |
| `TerminationByKubelet`   | `kubelet`                                                                  | Pod was terminated by `kubelet` due to node-pressure eviction or graceful node shutdown    |

## 3. Exclusions and Non-Disruption Failures

Not every Pod eviction or termination receives `DisruptionTarget`:

- **Container-Caused Limit Evictions**: Evictions triggered because a Pod's own containers exceeded their configured resource limits (such as ephemeral storage limits or container OOM kills) do **not** receive `DisruptionTarget`, because the failure is attributable to the Pod itself rather than an external cluster disruption.
- **Race / Timing Caveats**: Because `DisruptionTarget` is patched onto the Pod status before or alongside deletion, controllers inspecting terminated Pods should treat `DisruptionTarget` as a positive signal of external disruption rather than assuming every abrupt node crash (where `kubelet` cannot reach the API server before dying) can synchronously record the condition before `PodGC` runs.

## 4. Operational Integration

- **Job Retries (`podFailurePolicy`)**: Match `onPodConditions: [{type: DisruptionTarget}]` with `action: Ignore` so node drains, preemptions, and `NoExecute` taints do not consume `backoffLimit` retries.
- **Alerting and SLO Accounting**: Group Pod terminations by `DisruptionTarget` reason to distinguish scheduler preemption and voluntary drains (`EvictionByEvictionAPI`) from involuntary node loss (`DeletionByPodGC`) and node pressure (`TerminationByKubelet`).
  | Reason | Triggering Component | Cause |
  | :--- | :--- | :--- |
  | `PreemptionByScheduler` | `kube-scheduler` | Pod is being preempted to make room for a higher-priority Pod |
  | `DeletionByTaintManager` | Node lifecycle / Taint manager (`kube-controller-manager`) | Pod is being deleted due to a `NoExecute` taint on its Node that the Pod does not tolerate |
  | `EvictionByEvictionAPI` | API server Eviction subresource (`kubectl drain` / disruption controllers) | Pod was marked for eviction via the Eviction API |
  | `DeletionByPodGC` | Pod Garbage Collector (`kube-controller-manager`) | Pod is bound to a Node object that no longer exists and is being cleaned up |
  | `TerminationByKubelet` | `kubelet` | Pod was terminated by `kubelet` due to node-pressure eviction or graceful node shutdown |
