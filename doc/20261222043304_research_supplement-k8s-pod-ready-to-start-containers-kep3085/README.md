# Research Supplement: Kubernetes KEP-3085 -- `PodReadyToStartContainers` Condition

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track F (`F694-F696`)
- **Batch**: `21513-b523` (`offset-producer-seat`)
- **Canonical Sources**:
  - Kubernetes KEP-3085 Tracking Issue (`PodReadyToStartContainers` / sandbox creation condition): https://github.com/kubernetes/enhancements/issues/4138
  - Kubernetes Documentation (Pod Lifecycle -- Pod Conditions): https://kubernetes.io/docs/concepts/workloads/pods/pod-lifecycle/#pod-conditions

## Overview

Kubernetes KEP-3085 (originally introduced as `PodHasNetwork` and renamed to `PodReadyToStartContainers`) adds a dedicated Pod status condition (`type: PodReadyToStartContainers`) to `pod.status.conditions`. It reports whether the kubelet has successfully created the Pod sandbox via the Container Runtime Interface (CRI) and configured the Pod's networking (CNI setup), separating sandbox/network initialization from subsequent container image pulls and container startup.

## Lifecycle Semantics

1. **Initialization (`False`)**: When a Pod is first scheduled to a node, `PodReadyToStartContainers` is `False` until the kubelet's `SyncPod` loop successfully completes `RunPodSandbox` and CNI network attachment.
2. **Sandbox Ready (`True`)**: Once the Pod sandbox is created and assigned an IP/network namespace, the kubelet transitions `PodReadyToStartContainers` to `True`. Init containers and application containers can now be created and started inside that sandbox.
3. **Sandbox Loss / Termination (`False`)**: If the Pod sandbox dies, is recreated, or terminates after all containers exit (for example, `Succeeded` or `Failed` Jobs once the sandbox is torn down), the condition transitions back to `False`.

## Operational and Observability Value

- **Clearer Startup Attribution**: Previously, `Initialized: False` and `PodScheduled: True` conflated CNI/sandbox failures with slow container image pulls or failing init containers. With `PodReadyToStartContainers`, cluster autoscalers, startup-latency SLO monitors, and operators can immediately distinguish CNI/runtime sandbox delays from image-pull or workload failures.
- **Controller Readiness Hooks**: Custom controllers and mesh injectors can observe `PodReadyToStartContainers=True` to verify that network namespaces and Pod IPs are live before application containers finish readiness probes.
