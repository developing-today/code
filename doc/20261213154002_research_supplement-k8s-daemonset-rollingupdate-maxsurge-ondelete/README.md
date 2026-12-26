# Research Supplement: Kubernetes `DaemonSet` -- `RollingUpdate`, `maxSurge` & `OnDelete`

- **Batch**: `21513-b116` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F151`-`F153`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `apps/v1` `DaemonSet` pod lifecycle and rolling rollout controls from [Perform a Rolling Update on a DaemonSet -- Kubernetes Documentation](https://kubernetes.io/docs/tasks/manage-daemon/update-daemon-set/) and the [Kubernetes `DaemonSet` v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/apps/daemon-set-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Node-Scoped Pod Semantics

- **One Pod per Matching Node**: A `DaemonSet` ensures every node matching `.spec.template` node selectors/affinity runs a copy of the Pod (e.g., CNI agents, log collectors, node-local storage or metrics daemons).
- **Mandatory `restartPolicy`**: `.spec.template.spec.restartPolicy` MUST be `Always`.

### 2.2 `updateStrategy`: `RollingUpdate` vs. `OnDelete`

- **`RollingUpdate` (Default in `apps/v1`)**: Automatically replaces old DaemonSet pods with updated pods in a controlled rollout governed by:
  - **`maxUnavailable`** (default `1`, absolute count or percentage): Maximum number of DaemonSet pods that can be unavailable during the update.
  - **`maxSurge`** (default `0`, absolute count or percentage, rounded up to at least `1`): Maximum number of nodes with an existing available DaemonSet pod that can simultaneously run a new updated pod before the old pod is terminated.
  - **Mutual Constraint**: `maxSurge` **cannot be `0` if `maxUnavailable` is `0`** (and surge requires pods that do not bind conflicting exclusive `hostPort`s on the same node).
  - **`minReadySeconds`** (default `0`): Minimum seconds a newly created DaemonSet pod must remain Ready without container crashes before being considered available.
- **`OnDelete`**: After updating `.spec.template`, new pods are created only when an operator or external controller manually deletes old pods.

## 3. Architecture & Operational Guardrails

| Hazard                                            | Root Cause                                                                     | Guardrail                                                                                                          |
| ------------------------------------------------- | ------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| Surge rollout deadlocks with `hostPort` collision | Setting `maxSurge > 0` on a DaemonSet whose containers bind static `hostPort`s | Keep `maxSurge: 0` (and `maxUnavailable >= 1`) for `hostPort` daemons; use `maxSurge > 0` only for surge-safe pods |
| Rapid fleet-wide crashloop rollout                | Leaving `minReadySeconds: 0` on a DaemonSet without readiness probes           | Configure readiness probes and a non-zero `minReadySeconds` so bad DaemonSet revisions halt early                  |
| API validation rejection on rollout config        | Setting both `maxUnavailable: 0` and `maxSurge: 0`                             | Ensure at least one of `maxUnavailable` or `maxSurge` is non-zero                                                  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Perform a Rolling Update on a DaemonSet -- Kubernetes Documentation](https://kubernetes.io/docs/tasks/manage-daemon/update-daemon-set/)
- [`DaemonSet` v1 API Reference -- Kubernetes Documentation](https://kubernetes.io/docs/reference/kubernetes-api/apps/daemon-set-v1/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Rapid fleet-wide crashloop rollout | Leaving `minReadySeconds: 0` on a DaemonSet without readiness probes | Configure readiness probes and a non-zero `minReadySeconds` so bad DaemonSet revisions halt early |
  | API validation rejection on rollout config | Setting both `maxUnavailable: 0` and `maxSurge: 0` | Ensure at least one of `maxUnavailable` or `maxSurge` is non-zero |
