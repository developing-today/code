# Kubernetes `PodReadyToStartContainers` Condition (KEP-3633)

- **Track / Matrix Cells**: Track F (`F358`-`F360`)
- **Batch**: `21513-b271` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [Pod Conditions -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/workloads/pods/pod-condition/)
  - [Kubernetes 1.29: PodReadyToStartContainers Condition Moves to Beta](https://kubernetes.io/blog/2023/12/19/pod-ready-to-start-containers-condition-now-in-beta/)

## 1. Lifecycle Gap Addressed by KEP-3633

Before `PodReadyToStartContainers`, a Pod without init containers had `Initialized: True` set before its runtime sandbox or CNI networking was actually ready. Operators and controllers could not distinguish between a Pod blocked on container runtime sandbox creation / CNI network setup versus a Pod whose sandbox was live and actively pulling images or failing container startup.

## 2. Position in the Pod Condition Sequence

As the kubelet initializes a Pod, lifecycle conditions in `status.conditions` progress roughly in this order:

1. **`PodScheduled`**: The Pod has been assigned to a node.
2. **`PodReadyToStartContainers`**: The container runtime has created the Pod sandbox and the CNI plugin has configured Pod networking.
3. **`Initialized`**: All init containers have completed successfully (or set to `True` early when no init containers exist).
4. **`ContainersReady`**: All containers in the Pod pass readiness checks.
5. **`Ready`**: All containers are ready and any configured `readinessGates` evaluate to `True`, allowing Service endpoint inclusion.

## 3. State Transitions and Diagnostic Value

- **Transition to `True`**: Set by the kubelet once the container runtime finishes creating the Pod sandbox and CNI networking is attached.
- **Transition to `False`**: Set by the kubelet whenever it detects that the Pod does not have an active runtime sandbox with configured networking (for example, during initial sandbox setup, after a sandbox teardown/restart, or when a Pod terminates).
- **Feature Maturity**: Promoted to Beta in Kubernetes 1.29 and graduated to Stable in Kubernetes 1.37 (feature gate locked on).

## 4. Controller and Troubleshooting Guidance

- **Pinpointing CNI vs. Container Failures**: If `PodScheduled` is `True` while `PodReadyToStartContainers` remains `False`, inspect CRI runtime logs and CNI plugin events rather than container image pull or application logs.
- **Avoiding Misleading `Initialized` Checks**: Controllers waiting for Pod IP assignment or sandbox readiness should observe `PodReadyToStartContainers: True` rather than relying on `Initialized: True`, which is satisfied before sandbox creation on Pods without init containers.
