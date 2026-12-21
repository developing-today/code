# Kubernetes KEP-3939: Job `podReplacementPolicy` (`Failed` vs. `TerminatingOrFailed`) and `status.terminating`

- **Track / Cells**: Track F (`F355`-`F357`)
- **Batch**: `21513-b269`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

Historically, the Kubernetes `batch/v1` Job controller created a replacement Pod immediately when an existing Pod began terminating (receiving a `deletionTimestamp`), before the Pod actually reached a terminal phase. While this kept parallelism high during evictions or preemptions, it caused two serious operational problems:

1. **Resource Over-Subscription**: During graceful termination windows, both the terminating Pod and its newly created replacement consume cluster resources (such as scarce GPUs or strict batch quotas), temporarily exceeding `spec.parallelism`.
2. **Premature Failure Accounting**: A terminating Pod that ultimately exits cleanly as `Succeeded` could already be counted toward `.status.failed`, and Jobs using `podFailurePolicy` could spawn a replacement Pod before evaluating whether the failing Pod should have failed the entire Job.

**KEP-3939** (`JobPodReplacementPolicy` feature gate) resolves this by introducing `spec.podReplacementPolicy` and `.status.terminating` on `batch/v1` Jobs.

## Policy Values and Defaulting Rules

`spec.podReplacementPolicy` accepts two values:

- **`TerminatingOrFailed`** (legacy behavior): Replacement Pods are created as soon as an existing Pod starts terminating or enters `Failed`. Expected active count is `expectedPods = active`; exponential backoff starts when the Pod begins terminating or fails.
- **`Failed`**: Replacement Pods are created **only after** the previous Pod reaches the terminal `Failed` phase. Expected active count is `expectedPods = active + terminating`; exponential backoff starts once the Pod enters `Failed`.

**Defaulting and Validation**:

- When `spec.podFailurePolicy` is **not** set, `podReplacementPolicy` defaults to `TerminatingOrFailed` (preserving backwards compatibility).
- When `spec.podFailurePolicy` **is** set, `podReplacementPolicy` defaults to `Failed` -- and `Failed` is the **only** allowed value (`TerminatingOrFailed` is rejected by validation).

## `.status.terminating` Counter and Batch Queueing

KEP-3939 adds `.status.terminating` to Job status (updated in the same API call as existing status counters, incurring zero extra API writes). It reports the number of Job-owned Pods currently terminating and not yet in a terminal phase.

External queueing and quota controllers such as **Kueue** rely on `.status.terminating` together with `podReplacementPolicy: Failed` to track exact resource occupancy until terminating Pods have fully released their compute and accelerator capacity.

## Indexed Job Behavior

In `Indexed` completion mode, Pod replacement tracking is enforced per index, preventing duplicate Pods for the same index from running concurrently during graceful shutdown when `podReplacementPolicy: Failed` is configured.

## Primary Sources

- [Kubernetes KEP-3939: Allow replacement of Pods in a Job when fully terminated](https://github.com/kubernetes/enhancements/blob/master/keps/sig-apps/3939-allow-replacement-when-fully-terminated/README.md)
- [Kubernetes Blog (1.28): Improved failure handling for Jobs](https://kubernetes.io/blog/2023/08/21/kubernetes-1-28-jobapi-update/)
