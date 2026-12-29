# Research Supplement: Kubernetes KEP-3329 -- Retriable and Non-Retriable Pod Failures for Jobs (F535-F537)

- **Batch**: `21513-b404` (`code-producer-seat`)
- **Track**: Track F (`F535-F537`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `1a0ef4cf9e5806a8b304f5fe70394748fee3ec82`
- **Primary Sources**:
  - Kubernetes Enhancements KEP-3329: https://github.com/kubernetes/enhancements/blob/master/keps/sig-apps/3329-retriable-and-non-retriable-failures/README.md
  - Kubernetes 1.31 GA Announcement (August 19, 2024): https://kubernetes.io/blog/2024/08/19/kubernetes-1-31-pod-failure-policy-for-jobs-goes-ga/
  - Kubernetes Task Guide, Pod Failure Policy: https://kubernetes.io/docs/tasks/job/pod-failure-policy/
  - Kubernetes Concepts, Jobs: https://v1-34.docs.kubernetes.io/docs/concepts/workloads/controllers/job/

## 1. Specification Summary

**KEP-3329** introduces `.spec.podFailurePolicy` on `batch/v1` **Job** objects (graduated to **GA / stable in Kubernetes v1.31**). Prior to KEP-3329, all Pod failures incremented the Job's `.spec.backoffLimit` uniformly, causing two operational problems:

1. Infrastructure disruptions (such as spot/preemptible node shutdowns or evictions) consumed retry budget and caused long-running batch or ML Jobs to fail prematurely.
2. Deterministic software bugs (identifiable via specific non-zero exit codes or custom Pod conditions) wasted compute by retrying until `backoffLimit` was exhausted.

## 2. Rule Matching, Actions, and Controller Semantics

1. **Ordered Rule Evaluation**: `.spec.podFailurePolicy.rules` is evaluated in order for Pods in the `Failed` phase. The first matching rule applies and remaining rules are skipped. If no rule matches, default Job failure accounting applies (incrementing `backoffLimit` or `backoffLimitPerIndex`).
2. **Match Criteria**: Each rule matches either:
   - **Container exit codes (`onExitCodes`)**: optionally scoped to a specific `containerName` (matching a container or initContainer in the Pod template; when omitted, applies to all containers), using an operator (`In` / `NotIn`) and integer `values`.
   - **Pod conditions (`onPodConditions`)**: matches built-in disruption conditions (such as `DisruptionTarget`, populated for reasons including `DeletionByPodGC` and `TerminationByKubelet` covering graceful node shutdown, node-pressure eviction, or preemption for system-critical Pods) or user-supplied custom conditions (e.g., `ConfigIssue` added by a controller or webhook).
3. **Supported Actions**:
   - `Ignore`: do not count the failure toward `backoffLimit` or `backoffLimitPerIndex`, and create a replacement Pod.
   - `FailJob`: mark the entire Job as `Failed` (adding the `FailureTarget` condition with reason `PodFailurePolicy`) and terminate all running Pods.
   - `FailIndex`: fail only the index corresponding to the failed Pod when used with Indexed Jobs and `backoffLimitPerIndex`.
   - `Count`: apply default counting toward `backoffLimit` or `backoffLimitPerIndex`.
4. **Required Invariants**:
   - The Job's Pod template **must** set `.spec.restartPolicy: Never` to avoid race conditions between Kubelet container restarts and Job controller exit-code evaluation.
   - When `podFailurePolicy` is configured, Pods with a `deletionTimestamp` are not treated as failed until they reach a terminal phase (`Failed` or `Succeeded`), aligning with KEP-3939 (`podReplacementPolicy: Failed` as the default and only allowed replacement policy when `podFailurePolicy` is active).

## 3. Relevance to `developing-today/code`

- **Batch and CI Worker Orchestration**: Separating infrastructure disruptions (`Ignore` on `DisruptionTarget`) from deterministic worker exit codes (`FailJob` / `FailIndex`) directly models fault-tolerant batch execution pipelines without inflating retry budgets or masking deterministic failures.
- **State Machine Discipline**: Requiring `restartPolicy: Never` and terminal-phase waiting before replacement illustrates why distributed controllers must eliminate dual-actor retry races before applying policy-driven state transitions.
