# Research Supplement: Kubernetes Pod Disruption Conditions (`DisruptionTarget`) (F493-F495)

- **Batch**: `21513-b373` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes Documentation, _Pod Conditions_ (`DisruptionTarget`), https://kubernetes.io/docs/concepts/workloads/pods/pod-condition/
  - Kubernetes Documentation, _Disruptions_, https://kubernetes.io/docs/concepts/workloads/pods/disruptions/

## 1. Purpose of the `DisruptionTarget` Condition

Kubernetes adds a dedicated `type: DisruptionTarget` entry to `pod.status.conditions` when the control plane or kubelet marks a Pod for deletion or termination due to a cluster-initiated disruption. Unlike `pod.status.reason == "Evicted"` (which is only populated for kubelet-initiated evictions), `DisruptionTarget` gives controllers (such as `Job` `podFailurePolicy`) and observability pipelines a uniform signal to distinguish external infrastructure disruptions from application-level failures.

## 2. Standard `DisruptionTarget` Reason Values

| `reason` Value           | Emitting Component                              | Trigger Condition                                                                                                            |
| ------------------------ | ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `PreemptionByScheduler`  | `kube-scheduler`                                | Pod is being preempted to make room for a higher-priority Pod.                                                               |
| `DeletionByTaintManager` | Taint Manager (`kube-controller-manager`)       | Pod is being deleted due to a `NoExecute` node taint it does not tolerate.                                                   |
| `EvictionByEvictionAPI`  | Eviction API (`kubectl drain`, PDB-aware tools) | Pod has been marked for graceful eviction via the Kubernetes Eviction API.                                                   |
| `DeletionByPodGC`        | Pod Garbage Collector (`PodGC`)                 | Pod is bound to a Node that no longer exists and is being cleaned up (and marked failed if non-terminal).                    |
| `TerminationByKubelet`   | `kubelet`                                       | Pod was terminated by kubelet due to node-pressure eviction, graceful node shutdown, or preemption for system-critical Pods. |

## 3. Non-Qualifying Scenarios and Transient Semantics

- **Self-Inflicted Disruptions Excluded**: Evictions caused by the Pod exceeding its own container resource limits do **not** receive `DisruptionTarget`, because the failure was likely caused by the workload itself and would recur on retry.
- **Interrupted Disruptions**: A disruption may be interrupted before deletion completes. If the control plane does not finish deleting the Pod, the `DisruptionTarget` condition may remain present briefly and then be cleared automatically after some time.
- **Job `podFailurePolicy` Integration**: Batch `Job` and `CronJob` workloads can match `onPodConditions: [{type: DisruptionTarget}]` with `action: Ignore` so node drains, preemptions, or taints do not count against `backoffLimit`.

## 4. Operational Takeaways

1. **Match `DisruptionTarget` in `Job.spec.podFailurePolicy`** so voluntary drains and scheduler preemptions do not burn retry budgets and fail long-running batch jobs prematurely.
2. **Monitor `pod.status.conditions` rather than only `pod.status.reason == "Evicted"`** when tracking cluster-wide evictions, since Eviction API drains set `DisruptionTarget` (`EvictionByEvictionAPI`) without populating `pod.status.reason`.
3. **Pair PDBs with `AlwaysAllow` unhealthy Pod eviction policy** during node drains so misbehaving pods do not block cluster upgrades indefinitely.

- Kubernetes Documentation, _Pod Conditions_ (`DisruptionTarget`), https://kubernetes.io/docs/concepts/workloads/pods/pod-condition/
- Kubernetes Documentation, _Disruptions_, https://kubernetes.io/docs/concepts/workloads/pods/disruptions/
  | `reason` Value | Emitting Component | Trigger Condition |
  | --- | --- | --- |
  | `PreemptionByScheduler` | `kube-scheduler` | Pod is being preempted to make room for a higher-priority Pod. |
  | `DeletionByTaintManager` | Taint Manager (`kube-controller-manager`) | Pod is being deleted due to a `NoExecute` node taint it does not tolerate. |
  | `EvictionByEvictionAPI` | Eviction API (`kubectl drain`, PDB-aware tools) | Pod has been marked for graceful eviction via the Kubernetes Eviction API. |
  | `DeletionByPodGC` | Pod Garbage Collector (`PodGC`) | Pod is bound to a Node that no longer exists and is being cleaned up (and marked failed if non-terminal). |
  | `TerminationByKubelet` | `kubelet` | Pod was terminated by kubelet due to node-pressure eviction, graceful node shutdown, or preemption for system-critical Pods. |
