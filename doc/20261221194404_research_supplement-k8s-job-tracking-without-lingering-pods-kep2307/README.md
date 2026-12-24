# Research Supplement: Kubernetes KEP-2307 -- Job Tracking without Lingering Pods

- **Batch / Cell**: `21513-b505` / Track F (`F670-F672`)
- **Primary Reference**: Kubernetes Enhancement Proposal KEP-2307: Job Tracking without Lingering Pods (`https://github.com/kubernetes/enhancements/tree/master/keps/sig-apps/2307-job-tracking-without-lingering-pods`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Legacy Problem and Motivation

Historically, the Kubernetes Job controller computed `status.succeeded` and `status.failed` by listing and counting all existing Pods owned by the Job on every reconciliation loop. Consequently:

- Completed Pods had to **linger in etcd** until the Job itself was deleted. If a user or garbage collector deleted a finished Pod early, the Job controller lost count and spawned replacement Pods unnecessarily.
- Large batch Jobs with thousands of completions accumulated massive Pod counts in etcd and API server watch caches, straining cluster memory and control-plane latency.

## 2. Finalizer-Based Accounting Mechanism

KEP-2307 replaces live Pod recounting with durable, finalizer-backed incremental accounting:

1. **Finalizer attachment**: When the Job controller creates a Pod, it attaches the finalizer `batch.kubernetes.io/job-tracking` to the Pod.
2. **Staged status recording**: When a Pod reaches a terminal phase (`Succeeded` or `Failed`) or is marked for deletion, the Job controller first records the Pod's UID in `job.status.uncountedTerminatedPods.succeeded` or `job.status.uncountedTerminatedPods.failed`.
3. **Finalizer removal**: Once the UID is durably persisted in `uncountedTerminatedPods`, the controller removes the `batch.kubernetes.io/job-tracking` finalizer from the Pod. The Pod can now be freely deleted or garbage-collected without affecting Job progress.
4. **Counter increment**: After confirming the finalizer is removed, the controller increments `job.status.succeeded` / `job.status.failed` (and updates `completedIndexes` for Indexed Jobs) and removes the UID from `uncountedTerminatedPods`.

## 3. Correctness Guarantees and Edge Cases

- **No double-counting**: Recording the UID in `uncountedTerminatedPods` before removing the finalizer ensures that even if the controller crashes mid-sync, it will not count the same Pod twice upon restart.
- **External Pod deletion**: If a Pod is deleted while still running, the `batch.kubernetes.io/job-tracking` finalizer blocks immediate etcd removal until the Job controller observes its terminal state and accounts for it.
- **Graduation timeline**: Alpha in v1.22 (`JobTrackingWithFinalizers` feature gate), Beta in v1.23, enabled by default in v1.25, and Stable (GA) in v1.26.

## 4. Operational Guidance

- External automation and cluster operators can safely prune terminated Job Pods (for example via PodGC or custom cleanup controllers) without causing Job re-execution once the `batch.kubernetes.io/job-tracking` finalizer has been cleared.
- When debugging stuck terminating Pods owned by a Job, inspect `metadata.finalizers` for `batch.kubernetes.io/job-tracking` and verify `kube-controller-manager` Job controller health.
