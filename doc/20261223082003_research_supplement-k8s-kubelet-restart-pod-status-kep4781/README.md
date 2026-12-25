# Kubernetes KEP-4781: Restarting Kubelet Does Not Change Pod Status

- **Batch**: `21513-b587` (`Track F`, cells `F778-F780`)
- **Primary Reference**:
  - SIG Node KEP-4781 (`4781-kublet-restart-pod-status`): `https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/4781-kublet-restart-pod-status/README.md`

## Scope and Problem Addressed

Historically, restarting the `kubelet` (for example, during node upgrades or configuration reloads) caused the newly started `kubelet` to reset in-memory probe results and report running containers and Pods as `NotReady` until readiness and startup probes executed again. That transient flip removed healthy Pods from Service endpoints (`EndpointSlice`), causing avoidable traffic disruption even though the underlying containers never restarted. KEP-4781 preserves existing container `Started` and Pod `Ready` status across `kubelet` restarts.

## Key Kubelet Behavior Changes

1. **Propagate `Started` on First `SyncPod`**: After `kubelet` restarts, during the first `SyncPod` pass for an existing Pod, `kubelet` retrieves each container's `Started` field from the Pod status stored in the API server and propagates it to the newly constructed container status. If `Started` is `true`, the container is treated as already started so `startupProbe` is not re-triggered.
2. **Preserve Default Success in `doProbe` for Pre-Existing Running Containers**: When `doProbe` runs for the first time after a `kubelet` restart on a container that was already running prior to the restart, it skips marking an initial `Failure` status, allowing the probe state to inherit `Success` until an actual probe failure occurs on the next probe cycle.
3. **Preserve Pre-Existing `NotReady` State**: If a Pod's `Ready` condition was already `false` before the `kubelet` restarted (including restarts within `nodeMonitorGracePeriod`), `kubelet` keeps the container's `Ready` status `false` and refuses to transition the Pod to `Ready` until a readiness probe explicitly succeeds. This prevents previously unhealthy Pods from briefly flashing `Ready` after a `kubelet` restart.

## Trade-Offs and Rollback Profile

| Dimension                                          | Legacy Kubelet Behavior                                            | KEP-4781 Behavior                                                                                                |
| -------------------------------------------------- | ------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------- |
| Healthy running Pod during kubelet restart         | Flips to `NotReady` until probes re-run, dropping Service traffic. | Inherits `Started`/`Ready` state; Service traffic continues uninterrupted.                                       |
| Pod that became unhealthy _during_ kubelet restart | Immediately marked `NotReady` on restart.                          | Slightly delayed `NotReady` transition until the first post-restart probe fails.                                 |
| Pod that was `NotReady` _before_ kubelet restart   | Stays `NotReady`.                                                  | Explicitly kept `NotReady` until readiness probe succeeds.                                                       |
| Deployment / rollback risk                         | --                                                                 | Stateless startup-only logic; rollback requires only a kubelet restart without restarting running workload Pods. |

## Operational Takeaways

KEP-4781 eliminates false-positive endpoint churn during routine node maintenance and `kubelet` upgrades, while preserving fail-closed behavior for Pods that were already `NotReady` prior to the restart.
