# Research Supplement: Kubernetes StatefulSet `minReadySeconds` (KEP-2599)

- **Track / Slice**: Track F (F646-F648)
- **Batch**: `21513-b487` (`offset-producer-seat`)
- **Base Commit**: `9b5080e80b27f93a350d08a10837bb9afd6c20c5`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Documentation, _StatefulSets_ ([kubernetes.io/docs/concepts/workloads/controllers/statefulset/](https://kubernetes.io/docs/concepts/workloads/controllers/statefulset/)), _StatefulSet v1 API Reference_ ([kubernetes.io/docs/reference/kubernetes-api/apps/stateful-set-v1/](https://kubernetes.io/docs/reference/kubernetes-api/apps/stateful-set-v1/)), and Kubernetes Enhancements `#2599` (_Add `minReadySeconds` to StatefulSets_, [github.com/kubernetes/enhancements/issues/2599](https://github.com/kubernetes/enhancements/issues/2599))

## 1. Motivation and Graduation Status

Prior to **KEP-2599** (which graduated to **Stable in Kubernetes v1.25**), `Deployment`, `DaemonSet`, and `ReplicaSet` all supported `.spec.minReadySeconds`, while `StatefulSet` proceeded immediately to the next ordinal during a `RollingUpdate` as soon as the updated Pod reported `Ready`. For stateful workloads (databases, consensus clusters, message brokers) that briefly pass readiness checks before crashing on replication catch-up or cache warm-up, immediate progression could cascade a broken revision across multiple replicas.

## 2. API Semantics and Status Fields

| Field                                     | Semantics in `StatefulSet` (`apps/v1`)                                                                                                                                                                            |
| ----------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`.spec.minReadySeconds`**               | Optional integer (default **`0`**). Specifies the minimum number of seconds a newly created Pod must remain running and `Ready` **without any of its containers crashing** before it is considered **available**. |
| **`.status.availableReplicas`**           | Count of non-terminating Pods targeted by the `StatefulSet` that have been `Ready` for at least `minReadySeconds`.                                                                                                |
| **`.status.readyReplicas`**               | Count of Pods created for the `StatefulSet` with a `Ready` condition (regardless of whether `minReadySeconds` has elapsed).                                                                                       |
| **Rollout progression (`RollingUpdate`)** | When `minReadySeconds > 0`, the StatefulSet controller waits until each updated Pod becomes **available** (not merely `Ready`) before advancing the rolling update to the next ordinal.                           |

## 3. Operational Practices for Stateful Rollouts

1. **Catch post-startup crash loops early**: Setting `minReadySeconds` (for example, `30` to `120` seconds depending on replication and warm-up duration) pauses a `RollingUpdate` on the first canary ordinal (such as `N-1`, or combined with `.spec.updateStrategy.rollingUpdate.partition`) if the new image crashes shortly after passing its initial readiness probe.
2. **Coordinate with `maxUnavailable` (KEP-961) and PDBs**: When using `minReadySeconds` alongside `PodDisruptionBudget` or `maxUnavailable`, remember that a Pod does not count toward `availableReplicas` until the full soak window completes, intentionally slowing rollout velocity to preserve quorum stability.
3. **Avoid `terminationGracePeriodSeconds: 0`**: As emphasized in the StatefulSet documentation, never combine aggressive force-deletion (`terminationGracePeriodSeconds: 0`) with stateful rollouts; allow clean shutdown and full `minReadySeconds` stabilization between ordinals.
