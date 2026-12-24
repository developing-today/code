# Research Supplement: Kubernetes KEP-2232 -- Suspend Jobs

- **Primary source**: Kubernetes Enhancement Proposal KEP-2232, "Suspend Jobs" (`sig-apps`), Alpha in 1.21, Beta in 1.22, GA in Kubernetes 1.24.
- **Canonical URL**: `https://github.com/kubernetes/enhancements/tree/master/keps/sig-apps/2232-suspend-jobs`
- **Track / Batch**: Track F (`F679-F681`) / `21513-b512`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation: Pausing and Admission-Gating Batch Workloads

Before KEP-2232, creating a Kubernetes `Job` immediately caused the `job-controller` to spawn Pods up to `spec.parallelism`. Operators or higher-level batch schedulers (such as Kueue or Volcano) had no native, declarative way to create a `Job` in a paused state awaiting quota/capacity admission, or to pause a running `Job` temporarily without deleting the `Job` object and losing its completion history.

## 2. API Surface and Controller Semantics

KEP-2232 adds a boolean field `spec.suspend` (default `false`) to `batch/v1` `Job`:

1. **Created suspended (`spec.suspend: true`)**: The `job-controller` creates zero Pods, does not set `status.startTime`, and records a `Suspended` condition (`status: "True"`, `reason: "JobSuspended"`).
2. **Suspending an active Job (`false -> true`)**:
   - All currently active Pods belonging to the Job are deleted (terminated gracefully via normal Pod deletion).
   - Pods that already succeeded before suspension remain counted in `status.succeeded`; pods terminated solely because of suspension do **not** increment `status.failed` and do not count against `spec.backoffLimit`.
   - `status.startTime` is reset to `nil` so `spec.activeDeadlineSeconds` does not expire while the Job is paused.
   - A `Suspended` condition with `status: "True"` is appended to `status.conditions`.
3. **Resuming a Job (`true -> false`)**:
   - The `job-controller` transitions the `Suspended` condition to `status: "False"` (`reason: "JobResumed"`), sets a fresh `status.startTime`, and resumes creating Pods for the remaining completions.
4. **Already finished Jobs**: Setting `spec.suspend: true` on a `Complete` or `Failed` Job is a no-op with respect to Pod execution.

## 3. Interaction with `CronJob` and Batch Queuing Controllers

- **Pre-admission queuing (Kueue pattern)**: A mutating admission webhook can default `spec.suspend: true` on submitted `Job` objects; once cluster quota is reserved, the queue controller patches `spec.suspend: false` (and optionally injects node affinities/tolerations) to admit the workload cleanly.
- **Deadline behavior**: Because `status.startTime` resets on resume, `activeDeadlineSeconds` measures elapsed time since the most recent resume rather than cumulative wall time across multiple suspend/resume cycles.
- **Checkpointing responsibility**: Suspending an active Job terminates in-flight Pods; workloads expected to survive mid-run suspension must checkpoint progress externally or use `Indexed` completion mode so completed indices are not rerun.
