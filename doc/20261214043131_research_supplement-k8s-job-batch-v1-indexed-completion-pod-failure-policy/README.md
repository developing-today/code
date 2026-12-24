# Research Supplement: Kubernetes `Job` (`batch/v1`) -- Indexed Completion, `podFailurePolicy` & TTL Cleanup

- **Batch**: `21513-b141` (`code-producer-seat`)
- **Track / Cells**: Track F (`F184`-`F186`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `batch/v1` `Job` execution patterns -- specifically `completionMode: Indexed`, `backoffLimit`, `activeDeadlineSeconds`, `podFailurePolicy`, `restartPolicy` constraints, and `ttlSecondsAfterFinished` -- from the official [Kubernetes Jobs documentation](https://kubernetes.io/docs/concepts/workloads/controllers/job/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Execution Modes (`Indexed` vs. Work Queue) & `restartPolicy`

- **Indexed Completion (`completionMode: "Indexed"`)**: Each Pod receives a distinct integer completion index in the range `0` to `.spec.completions - 1`, allowing deterministic static sharding of partitioned batch inputs without an external coordinator.
- **Work-Queue Parallel Jobs**: When `.spec.completions` is omitted and `.spec.parallelism` is set, Pods coordinate among themselves or pull units from an external queue until the queue is drained and Pods exit cleanly.
- **Mandatory `restartPolicy`**: `Job` Pod templates permit only `restartPolicy: Never` or `restartPolicy: OnFailure` (never `Always`).

### 2.2 Failure Handling (`backoffLimit`, `podFailurePolicy`, `activeDeadlineSeconds`) & Cleanup

- **`backoffLimit` (default `6`)**: Caps the number of Pod failure retries before the Job transitions to `Failed`.
- **`podFailurePolicy`**: Evaluates ordered rules (for example, `action: FailJob` matched via `onExitCodes` for a specific `containerName`) to distinguish non-retryable application errors (fail immediately without burning retries) from transient infrastructure disruptions.
- **`activeDeadlineSeconds`**: Enforces a hard wall-clock ceiling on total Job runtime; once exceeded, all running Pods are terminated and the Job fails with reason `DeadlineExceeded`.
- **`ttlSecondsAfterFinished`**: Automatically deletes finished Jobs (`Complete` or `Failed`) and their dependent Pods after the specified TTL elapses, preventing unbounded etcd/API object accumulation.

## 3. Architecture & Operational Guardrails

| Hazard                                                   | Root Cause                                                                                            | Guardrail                                                                                                               |
| -------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| Retry storms on deterministic bad input / exit code `42` | Relying solely on default `backoffLimit: 6` without distinguishing permanent vs. transient exit codes | Define `podFailurePolicy` rules with `action: FailJob` on non-retryable `onExitCodes` (requires `restartPolicy: Never`) |
| Runaway batch job consuming cluster quota indefinitely   | Omitting `activeDeadlineSeconds` on external-I/O or lock-waiting Jobs                                 | Always set `activeDeadlineSeconds` alongside `backoffLimit` so stalled Pods terminate with `DeadlineExceeded`           |
| Completed Job and Pod objects accumulating in namespace  | Omitting `ttlSecondsAfterFinished` on high-frequency Jobs                                             | Set `ttlSecondsAfterFinished` (e.g., `3600`-`86400`s) after logs/metrics are shipped off-cluster                        |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Jobs -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/workloads/controllers/job/)
