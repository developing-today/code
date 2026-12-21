# Research Supplement: Kubernetes Process ID Limits & Reservations

- **Batch**: `21513-b170` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F223`-`F225`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Kubernetes Documentation: Process ID Limits And Reservations](https://kubernetes.io/docs/concepts/policy/pid-limiting/) (stable since Kubernetes v1.20) and [Kubelet Configuration (`v1beta1`)](https://kubernetes.io/docs/reference/config-api/kubelet-config.v1beta1/), detailing how Kubernetes protects nodes from fork bombs and PID exhaustion via node-level reservations, per-Pod kubelet PID caps, and `pid.available` eviction thresholds.

## 2. Node PID Reservations & Kernel `pid_max` (`F223`)

- **System and kubelet PID reservations**: Administrators reserve allocatable PIDs for the host OS and Kubernetes daemons (excluding them from Pod consumption) by passing `pid=<number>` inside `--system-reserved` and `--kube-reserved` kubelet options (or their `KubeletConfiguration` equivalents).
- **Kernel ceiling awareness**: Some Linux distributions default `/proc/sys/kernel/pid_max` to a low ceiling such as `32768`. High-density nodes should raise `/proc/sys/kernel/pid_max` before allocating generous per-Pod PID budgets.

## 3. Per-Pod PID Limits (`podPidsLimit`) (`F224`)

- **Node-level configuration, not Pod spec**: Unlike CPU and memory requests/limits, Pod-defined PID limits in `Pod.spec` are not supported. Instead, per-Pod PID caps are configured on each kubelet via `--pod-max-pids` or `podPidsLimit` in `KubeletConfiguration` (default `-1`, meaning unlimited).
- **Heterogeneity caveat**: Because `podPidsLimit` is node-scoped, a Pod's effective PID ceiling can vary depending on which node schedules it; Kubernetes recommends keeping PID limits and reservations uniform across nodes in a pool.

## 4. Hard PID Limits vs `pid.available` Eviction (`F225`)

- **Periodic eviction is not a hard cap**: Kubelet supports soft and hard eviction policies driven by the `pid.available` eviction signal. However, because kubelet evaluates eviction signals periodically, a fast fork bomb can still exhaust node PIDs and destabilize the host before eviction fires.
- **Hard enforcement via cgroup PID limits**: Per-Pod and per-Node PID limits enforce a synchronous kernel-level hard ceiling: once a Pod hits `podPidsLimit`, new `fork`/`clone` calls fail immediately inside that Pod while leaving sibling Pods and host system daemons unaffected. Whether the Pod is rescheduled depends on how the workload and its liveness/readiness probes react to allocation failures.

## 5. Actionable Engineering Takeaways

1. **Always set a finite `podPidsLimit` alongside `pid.available` eviction**: Eviction alone cannot stop rapid fork bursts; kernel-enforced `podPidsLimit` isolates blast radius synchronously.
2. **Standardize `podPidsLimit`, `--system-reserved=pid=...`, and `--kube-reserved=pid=...` across node pools**: Prevents workloads from failing unpredictably after rescheduling to a stricter node.
3. **Audit `/proc/sys/kernel/pid_max` on dense worker nodes**: Ensure `pid_max` comfortably exceeds `(maxPods * typical PIDs) + system/kube reservations`.

## 6. References

- [Kubernetes Documentation: Process ID Limits And Reservations](https://kubernetes.io/docs/concepts/policy/pid-limiting/)
- [Kubernetes Reference: Kubelet Configuration (`v1beta1`)](https://kubernetes.io/docs/reference/config-api/kubelet-config.v1beta1/)
