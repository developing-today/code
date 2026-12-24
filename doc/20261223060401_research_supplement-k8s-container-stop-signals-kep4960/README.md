# Kubernetes KEP-4960: Container Stop Signals (`ContainerStopSignals`)

## Scope and Context

- **Batch / Track**: `21513-b571` / Track F (`F757-F759`)
- **Primary Reference**: [KEP-4960: Container Stop Signals](https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/4960-container-stop-signals/README.md)
- **Tracking Issue**: [kubernetes/enhancements#4960](https://github.com/kubernetes/enhancements/issues/4960)
- **Release Milestone**: [Kubernetes v1.38 Release](https://kubernetes.io/blog/2026/12/16/kubernetes-v1-38-release/) (Alpha in v1.33, Beta in v1.38; `kubernetes#143690`, `containerd#11774`, `cri-o#9086`)

## Mechanism and API Surface

KEP-4960 introduces explicit container stop-signal control in the Pod specification so workload operators can override an image's default termination signal without rebuilding the container image:

1. **Pod Spec Field**: Adds an optional `ContainerSpec.Lifecycle.StopSignal` field typed as `Signal` (string mapped to Go `syscall.Signal` values).
2. **Pod Status Field**: Adds `ContainerStatus[].StopSignal` so the kubelet reports the effective stop signal back in Pod status for observability and auditing.
3. **CRI Propagation and Validation**: The kubelet passes the configured signal through CRI `ContainerConfig`, and runtimes validate the signal string via `ParseSignal` before applying it to container teardown.

## Resolution Precedence

When stopping a container, the effective signal follows a strict three-tier precedence order:

1. `ContainerSpec.Lifecycle.StopSignal` (highest precedence, explicit Pod-level override)
2. `STOPSIGNAL` directive baked into the container image metadata
3. Container runtime default (`SIGTERM` in `containerd` and `CRI-O`)

## Failure Modes and Operational Safeguards

- **Unhandled Signal Hang**: If `ContainerSpec.Lifecycle.StopSignal` specifies a signal that the container entrypoint ignores or fails to trap, the container will not exit cleanly; the kubelet waits until `terminationGracePeriodSeconds` (default `30s`) expires and then forcefully terminates the process with `SIGKILL`.
- **Runtime Alignment**: Because signal parsing and delivery cross the kubelet-to-CRI boundary, clusters must run CRI runtimes that implement the KEP-4960 `ContainerConfig` support (such as `containerd#11774` and `cri-o#9086`) to avoid falling back or rejecting Pod creation.
- **Verification**: Inspect `status.containerStatuses[].stopSignal` after Pod admission to confirm the effective signal matches operational expectations before relying on custom shutdown hooks.
