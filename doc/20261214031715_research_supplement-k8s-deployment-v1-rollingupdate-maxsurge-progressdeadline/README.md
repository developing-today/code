# Research Supplement: Kubernetes `Deployment` (`apps/v1`) RollingUpdate & Rollout Deadlines

- **Batch**: `21513-b139` (`code-producer-seat`)
- **Track / Cells**: Track F (`F181`-`F183`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `apps/v1` `Deployment` rollout strategies, percentage rounding rules for `maxSurge` and `maxUnavailable`, stall detection via `progressDeadlineSeconds`, and ReplicaSet retention via `revisionHistoryLimit` from the official [Kubernetes Deployments Concepts](https://kubernetes.io/docs/concepts/workloads/controllers/deployment/) and [Deployment v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/apps/deployment-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `RollingUpdate` vs. `Recreate` & Rounding Semantics

- **Strategy Types**: `RollingUpdate` (default) incrementally replaces old Pods with new ones without full downtime; `Recreate` terminates all existing Pods before creating new ones (causing downtime, used when old and new versions cannot coexist).
- **Asymmetric Percentage Rounding**: Under `spec.strategy.rollingUpdate`, both `maxSurge` (default `25%`) and `maxUnavailable` (default `25%`) accept either an absolute integer or a percentage of `spec.replicas`. Kubernetes converts percentages to absolute Pod counts by **rounding up** for `maxSurge` and **rounding down** for `maxUnavailable`.
- **Mutual Non-Zero Constraint**: `maxSurge` and `maxUnavailable` **cannot both be `0`** simultaneously (doing so would prevent any forward rollout progress).

### 2.2 Stall Detection (`progressDeadlineSeconds`) & Rollback History (`revisionHistoryLimit`)

- **`progressDeadlineSeconds` (default `600s`)**: Sets how long the Deployment controller waits for rollout progress before surfacing a status condition with reason `ProgressDeadlineExceeded`. Crucially, **the controller continues reconciling** after reporting `ProgressDeadlineExceeded` (it does not auto-rollback), and progress time is **not counted while the Deployment is paused** (`spec.paused: true`).
- **`revisionHistoryLimit` (default `10`)**: Bounds how many old ReplicaSets the Deployment retains for rollback (`kubectl rollout undo`). Setting `revisionHistoryLimit: 0` cleans up all old ReplicaSets and disables rollback entirely.

## 3. Architecture & Operational Guardrails

| Hazard                                                          | Root Cause                                                                                 | Guardrail                                                                                                                            |
| --------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------ |
| Zero-downtime rollout stalls on bad image without auto-recovery | Assuming `ProgressDeadlineExceeded` triggers an automatic Kubernetes rollback              | Wire CI/CD (`kubectl rollout status --timeout`) or a GitOps controller to detect `ProgressDeadlineExceeded` and explicitly roll back |
| Capacity dip during rollout of small replica sets               | Leaving `maxUnavailable: 25%` on 4-replica workloads when strict 100% capacity is required | Set `maxUnavailable: 0` and `maxSurge: 1` (or `25%`) for surge-first zero-capacity-loss rollouts                                     |
| Rollback unavailable during incident response                   | Setting `spec.revisionHistoryLimit: 0` to tidy ReplicaSets                                 | Retain at least `3`-`10` old ReplicaSets in production manifests                                                                     |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Deployments -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/workloads/controllers/deployment/)
- [Deployment (`apps/v1`) -- Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/apps/deployment-v1/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Zero-downtime rollout stalls on bad image without auto-recovery | Assuming `ProgressDeadlineExceeded` triggers an automatic Kubernetes rollback | Wire CI/CD (`kubectl rollout status --timeout`) or a GitOps controller to detect `ProgressDeadlineExceeded` and explicitly roll back |
  | Capacity dip during rollout of small replica sets | Leaving `maxUnavailable: 25%` on 4-replica workloads when strict 100% capacity is required | Set `maxUnavailable: 0` and `maxSurge: 1` (or `25%`) for surge-first zero-capacity-loss rollouts |
  | Rollback unavailable during incident response | Setting `spec.revisionHistoryLimit: 0` to tidy ReplicaSets | Retain at least `3`-`10` old ReplicaSets in production manifests |
