# Kubernetes Pod Scheduling Readiness (`spec.schedulingGates`, KEP-3521)

- **Batch**: `21513-b251` (`Track F`, cells `F331`-`F333`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - KEP-3521: Pod Scheduling Readiness: https://github.com/kubernetes/enhancements/blob/master/keps/sig-scheduling/3521-pod-scheduling-readiness/README.md
  - Kubernetes Tracking Issue `#113269` (Alpha Implementation of KEP-3521): https://github.com/kubernetes/kubernetes/issues/113269

## 1. Motivation: Pausing Scheduling Before `kube-scheduler` Wasted Cycles

External workload orchestrators, batch/gang schedulers, and quota or resource-provisioning controllers often need to hold newly created Pods until prerequisites (such as gang member arrival, dynamic quota approval, or external resource setup) are satisfied. Without a native scheduling-readiness gate, `kube-scheduler` repeatedly dequeued unready Pods, ran full Filter/Score cycles, marked them `Unschedulable`, and churned the backoff/unschedulable queues.

KEP-3521 introduces a declarative `.spec.schedulingGates` list on `PodSpec` and a new `PreEnqueue` extension point in the Scheduler Framework so gated Pods never enter the active scheduling cycle until all gates are cleared.

## 2. API Design & Invariants

```go
type PodSpec struct {
    // Each scheduling gate represents a scenario scheduling is blocked upon.
    // Scheduling is triggered only when SchedulingGates is empty.
    SchedulingGates []PodSchedulingGate
}

type PodSchedulingGate struct {
    // Unique name of the scheduling gate.
    Name string
}
```

### Why a List of Named Gates Instead of a Boolean?

A single boolean (`schedulingPaused: true/false`) was explicitly rejected because multiple independent controllers or mutating admission webhooks may each need to block a Pod for separate reasons. With a list of uniquely named `PodSchedulingGate` entries, each controller removes only its own gate; the Pod becomes scheduling-ready only when the list becomes empty.

### Validation & Status Semantics

- **No `nodeName` + `schedulingGates`**: The API server rejects creating a Pod with both a non-empty `spec.nodeName` and non-empty `spec.schedulingGates`, and disallows binding a Pod that still carries `schedulingGates`.
- **Condition & `kubectl` status**: Gated Pods receive a Pod condition `{type: PodScheduled, reason: SchedulingGated}` (instead of `Unschedulable`) and display `SchedulingGated` in the `STATUS` column of `kubectl get pod`.

## 3. Scheduler Framework `PreEnqueue` Extension Point

- **`PreEnqueuePlugin`**: Runs before a Pod is moved into `kube-scheduler`'s active queue.
- **`SchedulingGates` default plugin**: Checks whether `pod.Spec.SchedulingGates` is non-empty and blocks enqueueing without triggering Filter/Score plugins or emitting noisy failed-scheduling cycles.
- **Observability**: Execution latency is exposed via `scheduler_plugin_execution_duration_seconds{plugin="SchedulingGates"}`.

## 4. Operational Risks & Debugging

- **Scheduler never clears gates**: `kube-scheduler` treats `schedulingGates` as read-only. If an external controller crashes or is misconfigured and forgets to remove its gate, affected Pods remain `Pending` (`SchedulingGated`) indefinitely.
- **Ownership attribution**: Operators can inspect `.metadata.managedFields` on a stuck Pod to identify which controller or mutating webhook added or owns each remaining gate entry.
