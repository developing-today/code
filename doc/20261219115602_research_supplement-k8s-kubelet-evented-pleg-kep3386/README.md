# Research Supplement: Kubernetes KEP-3386 Kubelet Evented PLEG

- **Batch**: `21513-b393` (Track F, cells `F520-F522`)
- **Primary Sources**:
  - Kubernetes Enhancements Issue #3386, _Kubelet Evented PLEG for Better Performance_: <https://github.com/kubernetes/enhancements/issues/3386>
  - KEP-3386 Design Document (`sig-node`): <https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/3386-kubelet-evented-pleg/README.md>

## 1. Architecture: Optimization, Not Source of Truth

Generic PLEG (Pod Lifecycle Event Generator) detects unsolicited container state changes (normal exits, crashes, OOM kills) by polling the container runtime periodically. KEP-3386 (`EventedPLEG` feature gate, SIG Node) reduces detection latency by having kubelet subscribe to the CRI `GetContainerEvents` gRPC stream.

- **Targeted Relist Handoff**: On each valid `CONTAINER_STOPPED_EVENT` (validated for non-empty `pod_sandbox_status.metadata.uid`), Evented PLEG calls `GenericPLEG.RequestRelist(podUID)`.
- **Single Writer Invariant**: `GenericPLEG` remains the sole component that reads runtime state, updates PLEG records and the pod cache, and emits `PodLifecycleEvent` objects; global relists retain priority and continue at their normal period.
- **Fault Tolerance**: If the CRI event stream is unavailable, delayed, or drops events, kubelet falls back seamlessly to Generic PLEG polling without failing the PLEG health check; if the runtime is upgraded after kubelet, the watcher retries with backoff until `GetContainerEvents` becomes available.

## 2. Maturity and Rollout History

`EventedPLEG` entered Alpha in Kubernetes 1.25, briefly moved to Beta (default disabled) in 1.27, and was reverted to Alpha in 1.30 (with backports to 1.27.9, 1.28.6, and 1.29.1) to address nil-pointer, sidecar, and resource-pressure edge cases; it remains disabled by default unless explicitly enabled.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the KEP-3386 URLs resolve.
  - Kubernetes Enhancements Issue #3386, *Kubelet Evented PLEG for Better Performance*: <https://github.com/kubernetes/enhancements/issues/3386>
