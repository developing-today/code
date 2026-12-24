# Research Supplement: Kubernetes Job `successPolicy` (KEP-3998)

- **Batch**: `21513-b249` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F328`-`F330`)
- **Refs**: `#21513`, `#18437`, `#20785`

## Overview

By default, a Kubernetes `Indexed` Job (`batch/v1`) only succeeds once every completion index `0 .. (completions - 1)` has a succeeded Pod. Distributed training, leader-worker, and quorum batch workloads frequently finish cleanly once a specific leader index (e.g., index `0`) or a threshold count of indexes completes, while remaining worker Pods would otherwise run indefinitely.

KEP-3998 introduces `spec.successPolicy` on `Indexed` Jobs so the `job-controller` can declare early success and terminate lingering Pods deterministically.

## API Semantics & Validation Rules

1. **Rule Fields (`spec.successPolicy.rules[*]`)**:
   - Each rule MUST specify at least one of `succeededIndexes` (a set/range string of completion indexes, capped at 64 KiB) or `succeededCount` (an absolute integer count).
   - Rules are evaluated in order whenever Pod conditions update: `succeededIndexes` checks `.status.completedIndexes` and `succeededCount` checks `.status.succeeded` (or the count of succeeded indexes within `succeededIndexes` when both are set, enforcing `succeededCount <= |succeededIndexes|`).
   - Both `succeededIndexes` values and `succeededCount` MUST NOT exceed `.spec.completions`.
   - `spec.successPolicy` is **immutable** once created and is **restricted to `completionMode: Indexed`** Jobs (unsupported on `NonIndexed` Jobs).
2. **`SuccessCriteriaMet` vs. `Complete` Conditions**:
   - **`SuccessCriteriaMet`**: Set as soon as at least one `successPolicy` rule is satisfied; triggers termination of all lingering Pods.
   - **`Complete`**: Set once all Pods have finished terminating and either all indexes succeeded or `SuccessCriteriaMet=True` was already recorded.
   - **Monotonicity Invariants**: Status NEVER transitions from `SuccessCriteriaMet` to `Failed` or `FailureTarget`, and `SuccessCriteriaMet` is never removed once set (even if lingering Pods fail while being torn down or a `podFailurePolicy` / `backoffLimit` threshold is hit after success criteria are met).

## Engineering Takeaways

- **Leader-Driven Batch Termination**: Setting `succeededIndexes: "0"` cleanly models MPI/ML launcher jobs where index `0` determines job completion without custom sidecar kill scripts.
- **Controller Skew Awareness**: Because `successPolicy` is enforced by `kube-controller-manager`, API servers running one minor version ahead of the controller manager may accept `successPolicy` fields that an older controller ignores until upgraded.

## Primary Sources

- [KEP-3998: Job Success/Completion Policy](https://github.com/kubernetes/enhancements/blob/master/keps/sig-apps/3998-job-success-completion-policy/README.md)
- [Kubernetes API Reference -- Job `batch/v1`](https://kubernetes.io/docs/reference/kubernetes-api/batch/job-v1/)
- [Kubernetes Docs -- Jobs](https://kubernetes.io/docs/concepts/workloads/controllers/job/)
