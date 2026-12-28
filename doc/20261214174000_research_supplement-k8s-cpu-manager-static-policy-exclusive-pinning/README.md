# Research Supplement: Kubernetes CPU Manager -- `static` Policy & Exclusive CPU Pinning

- **Batch**: `21513-b168` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F220`-`F222`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Kubernetes Documentation: Control CPU Management Policies on the Node](https://kubernetes.io/docs/tasks/administer-cluster/cpu-management-policies/) (stable since Kubernetes v1.26), covering `none` vs `static` kubelet CPU policies, shared-pool vs exclusive-CPU eligibility, mandatory system CPU reservations, and safe node policy transitions.

## 2. `none` vs `static` Policy & Exclusive Pinning Rules (`F220`)

- **Configuration**: Enabled via the `--cpu-manager-policy` kubelet flag or `cpuManagerPolicy` in `KubeletConfiguration` (`none` default vs `static`).
- **Eligibility for exclusive CPUs**: Under the `static` policy, kubelet maintains a shared CPU pool for all `BestEffort` pods, `Burstable` pods, and `Guaranteed` containers with _fractional_ CPU requests. **Only** containers that belong to a `Guaranteed` QoS pod (`requests == limits` for CPU and memory) **and** specify _integer_ CPU requests are granted exclusive CPUs on the node, improving CPU cache affinity and lowering scheduling jitter for latency-sensitive workloads.

## 3. Mandatory CPU Reservations & Policy Options (`F221`)

- **Non-zero reservation requirement**: Enabling the `static` policy requires reserving greater than zero CPU via `--kube-reserved`, `--system-reserved`, and/or `--reserved-cpus`. Without a non-zero reservation, exclusive allocations could exhaust the shared pool completely and starve system daemons or non-Guaranteed pods.
- **Grouped policy option feature gates**: Optional extensions under `CPUManagerPolicyOptions` are gated in maturity groups via `CPUManagerPolicyBetaOptions` (enabled by default) and `CPUManagerPolicyAlphaOptions` (disabled by default).

## 4. Safe Policy Migration & `cpu_manager_state` Reset (`F222`)

- **Drain-and-reset procedure**: Because kubelet only applies CPU manager policy when spawning new pods and persists allocations in `/var/lib/kubelet/cpu_manager_state`, changing `cpuManagerPolicy` from `none` to `static` (or altering the set of online CPUs on a node) requires:
  1. Draining the node.
  2. Stopping `kubelet`.
  3. Deleting `/var/lib/kubelet/cpu_manager_state`.
  4. Updating `KubeletConfiguration` and restarting `kubelet`.
- **Failure mode if skipped**: Restarting kubelet with a changed policy while an old checkpoint file remains causes kubelet to crash-loop with `could not restore state from checkpoint: configured policy "static" differs from state checkpoint policy "none"`.

## 5. Actionable Engineering Takeaways

1. **Always pair `Guaranteed` QoS with whole-integer CPU values for pinned workloads**: Fractional requests (`1500m`) silently fall back to the shared pool even on `static`-policy nodes.
2. **Reserve explicit CPU for OS and Kubernetes daemons before enabling `static`**: Prevents kubelet startup rejection and shared-pool starvation.
3. **Automate node drain + `cpu_manager_state` cleanup in node-pool rollouts**: Treat CPU manager policy changes and CPU hotplug events as stateful kubelet resets.

## 6. References

- [Kubernetes Documentation: Control CPU Management Policies on the Node](https://kubernetes.io/docs/tasks/administer-cluster/cpu-management-policies/)
- **Eligibility for exclusive CPUs**: Under the `static` policy, kubelet maintains a shared CPU pool for all `BestEffort` pods, `Burstable` pods, and `Guaranteed` containers with _fractional_ CPU requests. **Only** containers that belong to a `Guaranteed` QoS pod (`requests == limits` for CPU and memory) **and** specify _integer_ CPU requests are granted exclusive CPUs on the node, improving CPU cache affinity and lowering scheduling jitter for latency-sensitive workloads.
