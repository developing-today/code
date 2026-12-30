# Research Supplement: Kubernetes Indexed Jobs, `podFailurePolicy`, and `backoffLimitPerIndex`

- **Batch**: `21513-b89` (`code-producer-seat`)
- **Track / Cells**: Track F (`F115`-`F117`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes batch workload controls from [Kubernetes Jobs](https://kubernetes.io/docs/concepts/workloads/controllers/job/), [Pod Failure Policy Task Guide](https://kubernetes.io/docs/tasks/job/pod-failure-policy/), and the [Job v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/batch/job-v1/). It covers static work partitioning with `completionMode: Indexed`, deterministic exit-code/condition routing via `podFailurePolicy`, and per-shard retry isolation via `backoffLimitPerIndex` and `maxFailedIndexes`.

## 2. Primary Specification & Grounded Mechanics

### 2.1 `completionMode: Indexed`

Setting `.spec.completionMode: Indexed` assigns each Pod a deterministic completion index from `0` to `.spec.completions - 1`. The Job completes only when one Pod has succeeded for every index (unless overridden by `successPolicy`). Kubernetes exposes each Pod's index through four channels:

1. Environment variable: `JOB_COMPLETION_INDEX`.
2. Pod annotation: `batch.kubernetes.io/job-completion-index`.
3. Pod label: `batch.kubernetes.io/job-completion-index` (default since Kubernetes v1.28).
4. Deterministic Pod hostname: `$(job-name)-$(index)` (enabling DNS peer addressing when paired with a headless Service).

### 2.2 `podFailurePolicy` Semantics

`.spec.podFailurePolicy` inspects failed Pods in order (first matching rule wins) using either `onExitCodes` (container exit codes; exit code `0` is forbidden with operator `In`) or `onPodConditions` (e.g., `DisruptionTarget` from node preemption/eviction), never both in the same rule, and applies one of four actions:

- **`FailJob`**: Immediately terminates the entire Job (adding the `FailureTarget` condition) without wasting retries -- ideal for non-retriable configuration or schema errors (e.g., exit code `42`).
- **`Ignore`**: Does not increment `backoffLimit` / `backoffLimitPerIndex` and recreates the Pod -- ideal for infrastructure disruptions (`DisruptionTarget`).
- **`Count`**: Counts the failure normally against the backoff budget.
- **`FailIndex`** (requires `backoffLimitPerIndex` on an Indexed Job): Immediately marks only the affected index as failed in `.status.failedIndexes` without burning remaining retries for that shard.

### 2.3 `backoffLimitPerIndex` and `maxFailedIndexes`

- Standard `.spec.backoffLimit` (default `6`) is a **shared** failure budget across the whole Job: one poison-pill shard can exhaust the budget and abort all healthy shards.
- Setting `.spec.backoffLimitPerIndex` (Indexed Jobs only) isolates retries per index (tracked via the Pod annotation `batch.kubernetes.io/job-index-failure-count`) and changes `.spec.backoffLimit` default to `2147483647` (`MaxInt32`).
- Setting `.spec.maxFailedIndexes` caps how many distinct indexes may fail before the entire Job is marked `Failed` and terminated early; if omitted (`null`), all remaining indexes continue to completion.

### 2.4 Hard API Constraints & Terminal-Phase Tracking

- **`restartPolicy: Never` Mandatory**: Both `podFailurePolicy` and `backoffLimitPerIndex` strictly require `.spec.template.spec.restartPolicy: Never`. With `OnFailure`, kubelet restarts containers in-place inside the same Pod so the Job controller never observes a terminal `Failed` Pod.
- **`podReplacementPolicy: Failed` Forced**: When `podFailurePolicy` is active, only `podReplacementPolicy: Failed` is permitted -- the Job controller waits until a terminating Pod reaches a terminal phase (`Failed` or `Succeeded`) before evaluating rules and creating a replacement, retaining a tracking finalizer until termination finishes.
- **Immutability**: `completionMode`, `podFailurePolicy`, `backoffLimitPerIndex`, and `maxFailedIndexes` are all immutable after Job creation.

## 3. Operational Pitfalls & Guardrails

| Pitfall                                                    | Symptom                                                         | Guardrail                                                                                                |
| ---------------------------------------------------------- | --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| Setting `restartPolicy: OnFailure` with `podFailurePolicy` | API server rejects Job manifest                                 | Always set `.spec.template.spec.restartPolicy: Never`                                                    |
| Omitting `Ignore` rule for `DisruptionTarget`              | Spot/preemptible node evictions burn application `backoffLimit` | Add an `onPodConditions: [{type: DisruptionTarget}]` rule with `action: Ignore` ahead of catch-all rules |
| One bad shard failing a 1,000-index batch                  | Shared `backoffLimit: 6` aborts 999 healthy shards              | Use `completionMode: Indexed` + `backoffLimitPerIndex` + bounded `maxFailedIndexes`                      |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Jobs -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/workloads/controllers/job/)
- [Handling Retriable and Non-Retriable Pod Failures with Pod Failure Policy -- Kubernetes](https://kubernetes.io/docs/tasks/job/pod-failure-policy/)
- [Job v1 API Reference -- Kubernetes](https://kubernetes.io/docs/reference/kubernetes-api/batch/job-v1/)
  | Pitfall | Symptom | Guardrail |
  | --- | --- | --- |
  | Setting `restartPolicy: OnFailure` with `podFailurePolicy` | API server rejects Job manifest | Always set `.spec.template.spec.restartPolicy: Never` |
  | Omitting `Ignore` rule for `DisruptionTarget` | Spot/preemptible node evictions burn application `backoffLimit` | Add an `onPodConditions: [{type: DisruptionTarget}]` rule with `action: Ignore` ahead of catch-all rules |
  | One bad shard failing a 1,000-index batch | Shared `backoffLimit: 6` aborts 999 healthy shards | Use `completionMode: Indexed` + `backoffLimitPerIndex` + bounded `maxFailedIndexes` |
