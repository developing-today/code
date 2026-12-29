# Research Supplement: Kubernetes KEP-1287 -- In-Place Update of Pod Resources

- **Batch / Track / Cells**: `21513-b465` / Track F (Kubernetes & Container Orchestration) / `F616-F618`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes SIG Node / SIG Autoscaling, _KEP-1287: In-place Update of Pod Resources_ (`InPlacePodVerticalScaling` feature gate; Alpha in v1.27, graduated to Beta and enabled by default in v1.33).
  - KEP specification: <https://www.kubernetes.dev/resources/keps/1287/>
  - Enhancements tracking issue: <https://github.com/kubernetes/enhancements/issues/1287>
  - Kubernetes v1.33 Beta announcement: <https://kubernetes.io/blog/2025/05/16/kubernetes-v1-33-in-place-pod-resize-beta/>

## 1. Motivation and Core API Model

Traditionally, Kubernetes Pod container CPU and memory requests and limits were immutable after Pod creation, forcing vertical autoscalers (such as VPA) to evict and recreate Pods to change resource allocations. KEP-1287 makes `spec.containers[*].resources` mutable for CPU and memory (including sidecar containers) so running containers can be resized in place without disruption whenever the runtime and workload permit.

Key API components:

- **`resize` subresource**: Updates to desired container resources are submitted via the Pod `resize` subresource (e.g., `kubectl patch pod <name> --subresource resize ...`, supported in `kubectl` v1.32+), isolating RBAC permissions for vertical scaling from arbitrary Pod spec mutation.
- **Desired vs. Actual resources**:
  - `spec.containers[*].resources` expresses **desired** CPU/memory requests and limits.
  - `status.containerStatuses[*].resources` reflects the **actual** resources currently configured on the running container (queried via extended CRI `UpdateContainerResources` and `ContainerStatus` APIs).
- **Immutable `resizePolicy`**: Per-container `resizePolicy` specifies whether changing CPU or memory requires restarting the container (`NotRequired` vs. `RestartContainer`). If a Pod's `restartPolicy` is `Never`, all `resizePolicy` entries must be `NotRequired` to pass validation.

## 2. Pod Resize Conditions and Kubelet State Machine

In the v1.33 Beta design, the deprecated `status.resize` field is replaced by two structured Pod conditions:

1. **`PodResizePending`**: Kubelet cannot immediately grant the requested resize.
   - `reason: Deferred`: The resize fits within the node's total capacity in theory, but sufficient free resources are not currently available; Kubelet re-queues and re-evaluates it as other pods terminate or scale down.
   - `reason: Infeasible`: The resize cannot be satisfied on this node and will never be retried (e.g., exceeds total node capacity, static Pod, swap enabled on container, or Guaranteed Pod with CPU/Memory Manager static policy).
2. **`PodResizeInProgress`**: Kubelet has accepted the resize and is actuating it via the CRI runtime; actuation errors are surfaced in the condition's message with `reason: Error`.

## 3. Explicit Non-Goals and Invariants

- **Pod QoS class is immutable**: In-place resize cannot transition a Pod between `Guaranteed`, `Burstable`, and `BestEffort` QoS classes (`PodStatus.QOSClass` remains fixed).
- **No automatic eviction/rescheduling on infeasible resize**: KEP-1287 explicitly leaves lifecycle decisions after an `Infeasible` or failed resize to the initiating controller (such as VPA or a workload operator).
- **Observability metrics**: Kubelet exposes `kubelet_container_requested_resizes_total`, `kubelet_pod_resize_duration_seconds`, `kubelet_pod_infeasible_resizes_total`, `kubelet_pod_pending_resizes`, `kubelet_pod_in_progress_resizes`, and `kubelet_pod_deferred_resize_accepted_total`.

## 4. Specification and Design Takeaways for Spec-Gen

- **Subresource RBAC modeling**: Spec-gen Kubernetes manifests for autoscalers must grant `patch`/`update` on `pods/resize` rather than broad `pods` write privileges.
- **Condition-driven reconciliation**: Controllers should watch `PodResizePending` (`Deferred` vs. `Infeasible`) and `PodResizeInProgress` rather than the deprecated `status.resize` field, and compare `spec.containers[*].resources` against `status.containerStatuses[*].resources` to detect convergence.

## 5. Verification Checklist (Integrator / Reviewer)

- Verify all primary-source URLs resolve cleanly.
- Confirm `resize` subresource, `PodResizePending` (`Deferred`/`Infeasible`), `PodResizeInProgress`, and QoS immutability against KEP-1287 and the v1.33 Beta release post.
- Confirm additive-only scope under `doc/20261220234502_research_supplement-k8s-in-place-pod-resize-kep1287/README.md`.
