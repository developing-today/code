# Track F Supplement (F97-F99): Kubernetes Indexed Jobs, backoffLimitPerIndex & podFailurePolicy

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Kubernetes, Containers & Cloud-Native Orchestration) -- `F97`, `F98`, `F99`
- **Created**: 2026-12-12T19:31:00Z

## 1. Scope & Motivation

Standard Kubernetes `NonIndexed` Jobs treat all Pod completions as
interchangeable and share a single global `backoffLimit` across every worker.
For embarrassingly parallel batch workloads (test suites, sharded ETL, ML
training), one poisoned shard can exhaust the shared retry budget and abort the
entire Job. `completionMode: Indexed`, `backoffLimitPerIndex` (GA in Kubernetes
v1.33), and `podFailurePolicy` provide per-shard identity, isolated retry
budgets, and exit-code-aware failure handling.

## 2. Indexed Completion Mode & Per-Index Retries (`F97`)

| Field                         | Scope & Requirement                              | Behavior                                                                                                                                                    |
| ----------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`completionMode: Indexed`** | Requires `spec.completions`                      | Assigns each Pod a stable index `0 .. completions-1`, injected via `JOB_COMPLETION_INDEX` env var and `batch.kubernetes.io/job-completion-index` annotation |
| **`backoffLimitPerIndex`**    | Requires `Indexed` mode + `restartPolicy: Never` | Caps retries independently per index; failed indexes are recorded in `status.failedIndexes` while healthy indexes continue                                  |
| **`maxFailedIndexes`**        | Optional cap with `backoffLimitPerIndex`         | Terminates the entire Job early if total failed indexes exceed this threshold; if omitted, all indexes run to completion                                    |

- **Default Global Limit Shift**: When `backoffLimitPerIndex` is specified,
  `spec.backoffLimit` defaults to `2147483647` (`MaxInt32`) instead of `6` so
  per-index budgets govern retry behavior cleanly.

## 3. `podFailurePolicy` Rules & Actions (`F98`)

- **Ordered First-Match Evaluation**: Rules under `spec.podFailurePolicy.rules`
  match either `onExitCodes` (optionally scoped to a specific `containerName`)
  or `onPodConditions` (e.g., `DisruptionTarget` from node preemption), and the
  first matching rule wins:
  - **`FailJob`**: Immediately mark the Job `Failed` and terminate all running
    Pods (ideal for non-retriable config or schema errors like exit code `42`).
  - **`Ignore`**: Do not increment the backoff counter and create a replacement
    Pod (ideal for infrastructure disruptions / spot evictions).
  - **`Count`**: Apply default backoff counting.
  - **`FailIndex`**: Short-circuit retries for only the failing index when used
    with `backoffLimitPerIndex`.
- **Mandatory `restartPolicy: Never`**: `podFailurePolicy` (and
  `backoffLimitPerIndex`) requires `restartPolicy: Never` in the Pod template,
  because `OnFailure` lets kubelet restart containers in-place before the Job
  controller can inspect a terminal `Failed` Pod.

## 4. Operational Best Practices (`F99`)

- **Wait for Terminal Phase on Eviction**: With `podFailurePolicy`, the Job
  controller uses `podReplacementPolicy: Failed` (waiting until a terminating
  Pod reaches `Failed` or `Succeeded` rather than counting `deletionTimestamp`
  as an immediate failure).
- **Automate Cleanup with `ttlSecondsAfterFinished`**: Pair long-running
  Indexed Jobs with `ttlSecondsAfterFinished` so finished Jobs and their Pod
  objects do not accumulate in etcd.

## 5. Primary References

- Kubernetes Documentation -- Jobs (`backoffLimitPerIndex`, `podFailurePolicy`):
  https://kubernetes.io/docs/concepts/workloads/controllers/job/
- Kubernetes Documentation -- Handling Retriable and Non-Retriable Pod Failures:
  https://kubernetes.io/docs/tasks/job/pod-failure-policy/
- Kubernetes Blog -- Kubernetes v1.33: Job's Backoff Limit Per Index Goes GA (May 2025):
  https://kubernetes.io/blog/2025/05/13/kubernetes-v1-33-jobs-backoff-limit-per-index-goes-ga/
  | Field | Scope & Requirement | Behavior |
  | --- | --- | --- |
  | **`completionMode: Indexed`** | Requires `spec.completions` | Assigns each Pod a stable index `0 .. completions-1`, injected via `JOB_COMPLETION_INDEX` env var and `batch.kubernetes.io/job-completion-index` annotation |
  | **`backoffLimitPerIndex`** | Requires `Indexed` mode + `restartPolicy: Never` | Caps retries independently per index; failed indexes are recorded in `status.failedIndexes` while healthy indexes continue |
  | **`maxFailedIndexes`** | Optional cap with `backoffLimitPerIndex` | Terminates the entire Job early if total failed indexes exceed this threshold; if omitted, all indexes run to completion |
