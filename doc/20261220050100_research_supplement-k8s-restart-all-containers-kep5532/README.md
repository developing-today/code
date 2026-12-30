# Research Supplement: Kubernetes KEP-5532 (Restart All Containers on Container Exits)

- **Batch**: `21513-b427` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F565-F567`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - KEP-5532 Proposal: https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/5532-restart-all-containers-on-container-exits/README.md
  - KEP-5532 Tracking Issue: https://github.com/kubernetes/enhancements/issues/5532
  - Kubernetes v1.35 Blog Post: https://kubernetes.io/blog/2026/01/02/kubernetes-v1-35-restart-all-containers/

## 1. Motivation and API Extension

KEP-5532 extends the `ContainerRestartRules` API (which graduated to Beta in Kubernetes v1.35) by introducing a new `ContainerRestartRuleAction` enum value: `RestartAllContainers` alongside the existing `Restart` action.

Without `RestartAllContainers`, workloads that need a watcher or sidecar exit to reset an entire pod must couple processes inside a single container or force full pod recreation through a controller. In-place pod restart restores the entire pod to a known clean state while avoiding scheduling latency and resource churn.

## 2. Two-Phase Kubelet In-Place Restart Semantics

When a container terminates with an exit condition matching a `restartPolicyRules` entry whose action is `RestartAllContainers`, the kubelet executes an in-place pod restart in two phases:

1. **Pod Termination Phase**:
   - The kubelet sets the `AllContainersRestarting` `PodCondition` to `True` on the Pod status.
   - All running containers are killed without ordering; termination grace periods are not respected, and `preStop` hooks are best-effort only.
   - All init and regular containers (including previously exited containers) are removed from the container runtime so kubelet can unambiguously distinguish pre-restart exits from post-restart failures, while `ContainerStatuses` remain in the API and restart counts increment.
   - Ephemeral containers are terminated and not restarted.
   - Once all containers are removed from the runtime, kubelet sets `AllContainersRestarting` to `False`.
2. **Pod Restart Phase**:
   - Init containers re-run from scratch to re-establish clean initialization state.
   - Regular and sidecar containers restart regardless of their individual restart policies.

## 3. Preserved Pod Resources

In-place restart preserves the pod-level execution environment:

- Pod sandbox, UID, IP address, network namespace, user namespace, and ID mappings.
- Attached devices and all volumes, including `emptyDir` and mounted PVC volumes.
- Existing probe configurations (no changes to probes).

## 4. Feature Gate, Graduation, and Skew Behavior

- **Feature Gate**: `RestartAllContainersOnContainerExits` (Alpha in Kubernetes v1.35 via `kubernetes#134345`; Beta in Kubernetes v1.36 via `kubernetes#136681`, alongside log retention on removal in `kubernetes#136963` and `LastTerminationStatus` fixes in `kubernetes#136964`).
- **Version Skew / Downgrade**: API servers should be upgraded before kubelets. If a pod with a `RestartAllContainers` rule lands on an older kubelet or a kubelet with the feature gate disabled, the rule is ignored and the pod falls back to its `restartPolicy`.
- **Latency Target**: KEP-5532 targets restarting the pod within 1 minute of CRI exit detection, with a simple 2-container pod restarting its first container within 5 seconds in 99% of cases.

## 5. Verification Checklist (Integrator)

- Confirm all primary-source URLs above resolve cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
