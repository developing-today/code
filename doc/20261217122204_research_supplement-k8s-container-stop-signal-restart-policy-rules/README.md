# Kubernetes Container StopSignal, Sleep Lifecycle Actions, and restartPolicyRules (In-Place Pod Restarts)

- **Track / Cells**: Track F (`F394`-`F396`)
- **Batch / Seat**: `21513-b298` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [Kubernetes: Container Lifecycle Hooks](https://kubernetes.io/docs/concepts/containers/container-lifecycle-hooks/)
  - [Kubernetes: Termination of Pods](https://kubernetes.io/docs/concepts/workloads/pods/pod-termination/)
  - [Kubernetes: Pod Lifecycle](https://kubernetes.io/docs/concepts/workloads/pods/pod-lifecycle/)
  - [Kubernetes v1.33: Updates to Container Lifecycle](https://kubernetes.io/blog/2025/05/14/kubernetes-v1-33-updates-to-container-lifecycle/)

## 1. Custom Container Stop Signals (`lifecycle.stopSignal`)

Historically, customizing the POSIX signal sent during container shutdown required baking a `STOPSIGNAL` directive into the OCI container image. Kubernetes introduced `lifecycle.stopSignal` (alpha in v1.33 via `ContainerStopSignals`, Beta and enabled by default in v1.38) so Pod manifests can override the stop signal declaratively without rebuilding images.

### Signal Precedence Order

1. **Pod `container.lifecycle.stopSignal`**: If set in the Pod spec and supported by the container runtime (`containerd` / `CRI-O`), kubelet directs the runtime to send this signal.
2. **Container Image `STOPSIGNAL`**: Fallback if `lifecycle.stopSignal` is unset.
3. **Runtime Default (`SIGTERM`)**: Fallback used by both `containerd` and `CRI-O` when neither the Pod spec nor image specifies a stop signal.

- **Version Skew Constraint**: Both the Kubernetes control plane/kubelet and the node's container runtime (`containerd` or `CRI-O`) must support custom stop signals for the override to take effect.
- **Use Cases**: Graceful draining for workloads that treat `SIGQUIT` (NGINX), `SIGINT` (PostgreSQL fast shutdown), or `SIGUSR1` differently from `SIGTERM` without maintaining separate wrapper images.

## 2. Container Lifecycle Hook Handlers and Zero-Duration `sleep`

Containers expose `postStart` (runs concurrently with the container entrypoint; failure kills the container) and `preStop` (blocks termination until completion or grace-period expiry; kubelet requests a 2-second extension if `preStop` outlives `terminationGracePeriodSeconds`, followed by `SIGKILL`).

| Handler Type | Mechanism                                                        | Key Semantics & Evolution                                                                                                                                                                       |
| ------------ | ---------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `exec`       | Runs a command inside the container's cgroups and namespaces     | Consumes container CPU/memory quota; requires a binary inside distroless/minimal images.                                                                                                        |
| `httpGet`    | Issues an HTTP request to a container endpoint                   | Single-delivery best effort (at-least-once if kubelet restarts mid-hook).                                                                                                                       |
| `sleep`      | Kubelet-managed pause (`time.Sleep`) with no in-container binary | Enabled by default since v1.30; `PodLifecycleSleepActionAllowZero` graduated to Beta (enabled by default) in v1.33, allowing `seconds: 0` as a clean no-op override in Helm/Kustomize overlays. |

## 3. Exit-Code `restartPolicyRules` and In-Place Pod Restarts

Kubernetes extends container-level `restartPolicy` (`Always`, `OnFailure`, `Never`) with ordered **`restartPolicyRules`** evaluated on container exit:

- **Condition Matching**: Each rule matches an `exitCodes` condition against a list of exit codes and applies an action (such as `Restart` or `RestartAllContainers`).
- **First-Match Precedence**: Rules are evaluated sequentially; the first matching rule wins. If no rule matches, kubelet falls back to the container's configured `restartPolicy`.

### In-Place Pod Restart (`RestartAllContainers`) Semantics

When a `RestartAllContainers` action fires, kubelet restarts the Pod in place rather than deleting and rescheduling it:

1. **Fast Termination**: All running containers in the Pod are terminated immediately; `terminationGracePeriodSeconds` is NOT honored and configured `preStop` hooks are NOT executed.
2. **Resource Preservation**: The Pod retains its UID, IP address, network namespace, Pod sandbox, attached devices, and mounted volumes (including `emptyDir`).
3. **Observability & Startup Sequence**: Kubelet sets the `PodRestartInPlace` condition to `True` during teardown, then resets it to `False` and re-runs the full startup sequence (init containers in order, followed by native sidecar and regular containers).

## 4. Operational Guardrails

- **Distroless Shutdown Hygiene**: Prefer `lifecycle.preStop.sleep` (with `seconds: 0` overrides where disabled) over `exec: ["sleep", "..."]` so minimal images do not need a shell or coreutils.
- **Avoid Mixing `RestartAllContainers` with Stateful Flush Expectations**: Because `RestartAllContainers` skips `preStop` hooks and `terminationGracePeriodSeconds`, ensure workloads using it tolerate abrupt termination or flush checkpoints before exiting with the trigger exit code.
  | Handler Type | Mechanism | Key Semantics & Evolution |
  | --- | --- | --- |
  | `exec` | Runs a command inside the container's cgroups and namespaces | Consumes container CPU/memory quota; requires a binary inside distroless/minimal images. |
  | `httpGet` | Issues an HTTP request to a container endpoint | Single-delivery best effort (at-least-once if kubelet restarts mid-hook). |
  | `sleep` | Kubelet-managed pause (`time.Sleep`) with no in-container binary | Enabled by default since v1.30; `PodLifecycleSleepActionAllowZero` graduated to Beta (enabled by default) in v1.33, allowing `seconds: 0` as a clean no-op override in Helm/Kustomize overlays. |
