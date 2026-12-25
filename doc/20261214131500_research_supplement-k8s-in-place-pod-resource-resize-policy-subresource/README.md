# Research Supplement: Kubernetes In-Place Pod & Container Resource Resize (`resizePolicy`)

- **Batch**: `21513-b159` (`code-producer-seat`)
- **Track / Cells**: Track F (`F208`-`F210`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes documentation for [Resize CPU and Memory Resources assigned to Containers](https://kubernetes.io/docs/tasks/configure-pod-container/resize-container-resources/) and [Resize CPU and Memory Resources assigned to Pods](https://kubernetes.io/docs/tasks/configure-pod-container/resize-pod-resources/), covering the `/resize` subresource, desired vs actual resource tracking, `resizePolicy` semantics, Pod-level resource envelopes, and operational limitations.

## 2. Desired vs Actual State and the `/resize` Subresource (`F208`)

In-place Pod Resize makes container CPU and memory requests/limits mutable on running Pods without recreating the Pod:

- **Desired resources**: `spec.containers[*].resources` (and Pod-level `spec.resources` where enabled) record desired CPU and memory. Updates are applied via the Pod's `resize` subresource (`kubectl patch --subresource resize`).
- **Actual vs allocated status**: `status.containerStatuses[*].resources` reflects the live resources currently enforced on the running container (the primary field for monitoring/validation), whereas `status.containerStatuses[*].allocatedResources` tracks kubelet-confirmed scheduling allocations.

## 3. `resizePolicy` Semantics and Pod-Level Envelope Coupling (`F209`)

Each container declares per-resource `resizePolicy` entries (`resourceName: cpu | memory`) with `restartPolicy` set to:

- **`NotRequired` (default)**: Apply the updated cgroup limits to the running container without restarting it.
- **`RestartContainer`**: Restart the container to apply the new allocation (commonly required for memory-sensitive runtimes such as JVM/Go heaps). If both CPU (`NotRequired`) and memory (`RestartContainer`) change together, the container restarts.
- **`Pod.spec.restartPolicy: Never` constraint**: Pods with `restartPolicy: Never` MUST set `NotRequired` for all `resizePolicy` entries.
- **Pod-level envelope interaction**: Pod-level `spec.resources` has no Pod-level restart policy, but resizing a Pod-level limit still triggers a container's `RestartContainer` policy if that container omitted its own explicit limit and implicitly inherited the Pod-level limit.

## 4. Operational and Platform Limitations (`F210`)

- **CPU and memory only**: Other resource types cannot be resized in-place, and once set, requests/limits can be changed but not removed entirely.
- **Memory decreases & swap**: Decreasing memory _limits_ (or resizing memory requests on swap-enabled Pods) is disallowed unless memory's `resizePolicy` is `RestartContainer`.
- **Unsupported targets**: Non-restartable init containers, ephemeral containers, Windows Pods, and Pods under static CPU/Memory manager policies cannot be resized in-place (sidecar containers are supported). Resizing memory-backed `emptyDir` (`medium: Memory`) requires Linux **cgroup v2** (rejected as infeasible on cgroup v1).

## 5. Actionable Engineering & Lint Takeaways

1. **Set `cpu: NotRequired` and `memory: RestartContainer` explicitly for runtimes that size heaps at startup**: Avoid silent OOM kills when memory limits change on fixed-heap processes.
2. **Validate resize completion against `status.containerStatuses[*].resources`, not `spec`**: `spec` reflects desired state even while a resize is deferred or infeasible.
3. **Require cgroup v2 nodes before relying on in-place `emptyDir` (`medium: Memory`) resizes**: Plan explicit fallback paths on mixed-cgroup clusters.

## 6. References

- [Kubernetes Docs: Resize CPU and Memory Resources assigned to Containers](https://kubernetes.io/docs/tasks/configure-pod-container/resize-container-resources/)
- [Kubernetes Docs: Resize CPU and Memory Resources assigned to Pods](https://kubernetes.io/docs/tasks/configure-pod-container/resize-pod-resources/)
- **Memory decreases & swap**: Decreasing memory _limits_ (or resizing memory requests on swap-enabled Pods) is disallowed unless memory's `resizePolicy` is `RestartContainer`.
