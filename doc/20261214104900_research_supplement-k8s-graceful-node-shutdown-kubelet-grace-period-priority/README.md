# Research Supplement: Kubernetes Graceful Node Shutdown & Kubelet Eviction Phases

- **Batch**: `21513-b154` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F202`-`F204`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Kubernetes [Node Shutdowns](https://kubernetes.io/docs/concepts/cluster-administration/node-shutdown/) guide and [Graceful Node Shutdown](https://kubernetes.io/blog/2021/04/21/graceful-node-shutdown-beta/) documentation, covering kubelet's two-phase graceful shutdown configuration, Pod priority-based shutdown windows, systemd-logind inhibitor conflicts, and non-graceful node shutdown recovery.

## 2. Two-Phase Shutdown and `KubeletConfiguration` Defaults (`F202`)

When a node receives a planned system shutdown signal (for example, `systemctl poweroff`, `shutdown -h now`, or cloud VM stop/preemption), kubelet detects the shutdown via systemd inhibitor locks (or Windows shutdown handling, Beta and enabled by default since Kubernetes v1.34) and stops accepting new Pods (even Pods already bound to the node).

Kubelet terminates running Pods in **two sequential phases** controlled by `KubeletConfiguration`:

- **`shutdownGracePeriod`**: Total duration the node delays shutdown across both phases.
- **`shutdownGracePeriodCriticalPods`**: Portion of `shutdownGracePeriod` reserved at the end for critical Pods (must be strictly less than `shutdownGracePeriod`).
- **Budget split**: For example, with `shutdownGracePeriod: 30s` and `shutdownGracePeriodCriticalPods: 10s`, kubelet reserves the first 20 seconds (`30 - 10`) for regular Pods and the final 10 seconds for critical Pods.
- **Zero-by-default caveat**: Both options default to `0` -- graceful node shutdown is effectively inactive until operators explicitly configure non-zero durations matching their OS/cloud shutdown ceiling.

## 3. Priority-Based Shutdown, Cancellations & `logind` Conflicts (`F203`)

- **Pod Priority-based graceful node shutdown**: Allows finer-grained per-priority-class shutdown windows (for example, `priorityClass` `100000 -> 10s`, `10000 -> 180s`, `1000 -> 120s`, `0 -> 60s`) instead of a binary regular-vs-critical split.
- **Evicted Pod status & cancelled shutdowns**: Evicted Pods transition to `Terminated` with message `"Pod was terminated in response to imminent node shutdown"`. If the host shutdown is subsequently cancelled, the Node returns to `Ready`, but Pods that already began terminating are **not** restored by kubelet and must be rescheduled.
- **Debian `unattended-upgrades` conflict**: The default Debian `unattended-upgrades` systemd-logind configuration conflicts with kubelet's inhibitor lock whenever `shutdownGracePeriod > 30s`, causing kubelet to fail lock acquisition unless `/etc/systemd/logind.conf.d/unattended-upgrades-logind-maxdelay.conf` is masked (symlinked to `/dev/null`).

## 4. Non-Graceful Node Shutdown Recovery (`F204`)

When a node fails abruptly (power loss or kernel panic) without kubelet detecting shutdown, StatefulSet Pods with ReadWriteOnce volumes can remain stuck in `Terminating`. Applying the `node.kubernetes.io/out-of-service=nodeshutdown:NoExecute` taint triggers two-phase non-graceful recovery:

1. Force-delete Pods lacking matching `out-of-service` tolerations.
2. Immediately perform volume detach operations so replacement Pods can attach volumes on healthy nodes.

## 5. Actionable Engineering & Lint Takeaways

1. **Explicitly set non-zero `shutdownGracePeriod` and `shutdownGracePeriodCriticalPods` in `KubeletConfiguration`**: Match cloud preemption/stop windows and ensure `shutdownGracePeriodCriticalPods < shutdownGracePeriod`.
2. **Audit `systemd-logind` `InhibitDelayMaxSec` and mask Debian `unattended-upgrades-logind-maxdelay.conf` when `shutdownGracePeriod > 30s`**: Prevent silent inhibitor-lock failures on Linux nodes.
3. **Document `out-of-service` taint procedures for ungraceful node loss**: Avoid manual force-delete without volume detach on StatefulSet workloads.

## 6. References

- [Kubernetes Docs: Node Shutdowns](https://kubernetes.io/docs/concepts/cluster-administration/node-shutdown/)
- [Kubernetes Blog: Graceful Node Shutdown Goes Beta](https://kubernetes.io/blog/2021/04/21/graceful-node-shutdown-beta/)
