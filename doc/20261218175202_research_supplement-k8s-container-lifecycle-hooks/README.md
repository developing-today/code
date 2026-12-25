# Research Supplement: Kubernetes Container Lifecycle Hooks

- **Batch**: `21513-b357` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F472`-`F474`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Documentation, _Container Lifecycle Hooks_ -- https://kubernetes.io/docs/concepts/containers/container-lifecycle-hooks/

## 1. Hook Types (`PostStart` and `PreStop`) and Handler Mechanisms (F472)

Kubernetes exposes two container lifecycle hooks managed directly by the `kubelet` under `spec.containers[*].lifecycle`:

- **`PostStart`**:
  - Invoked immediately after a container is created, **asynchronously with respect to the container `ENTRYPOINT`** (there is NO guarantee that `PostStart` runs before `ENTRYPOINT` starts).
  - Blocks container transition to `Running` state until the handler completes; if the handler fails (non-zero exit or non-2xx HTTP), the `kubelet` kills the container and applies the Pod's `restartPolicy`.
- **`PreStop`**:
  - Invoked synchronously immediately before a container is terminated due to an API deletion request, liveness/startup probe failure, preemption, or resource contention (NOTE: `PreStop` is NOT invoked if the container has already exited cleanly or crashed on its own).
  - Must complete (or hit `terminationGracePeriodSeconds`) before the `kubelet` sends `SIGTERM` to PID 1.
- **Supported Handlers**:
  1. `exec`: Runs a command inside the container's cgroups and namespaces (resource consumption counts against the container's limits).
  2. `httpGet`: Executes an HTTP GET request against a specific endpoint on the container.
  3. `sleep` (beta/GA in recent Kubernetes releases): Pauses the container for a specified duration (`seconds`) without requiring a `/bin/sleep` binary inside distroless images.

## 2. Termination Grace Period Interaction and Delivery Guarantees (F473)

- **Shared `terminationGracePeriodSeconds` Budget**: The `terminationGracePeriodSeconds` countdown begins **when `PreStop` starts**, NOT after `PreStop` finishes. If `PreStop` still runs when the grace period expires, `kubelet` grants a small 2-second buffer after sending `SIGTERM` before issuing `SIGKILL` (meaning a slow `PreStop` can starve the application's own `SIGTERM` shutdown window).
- **At-Least-Once Delivery**: Hook calls are guaranteed **at-least-once**; handlers MUST be idempotent because a `kubelet` restart mid-execution can re-invoke a hook.
- **Failure Logging**: Hook failures do not appear in standard container stdout/stderr logs; instead, the `kubelet` emits `FailedPostStartHook` or `FailedPreStopHook` Kubernetes Events on the Pod.

## 3. Spec-Gen Invariants and Test Targets (F474)

- **Graceful Traffic Draining Pattern**: Because `EndpointSlice` removal and `kube-proxy`/ingress propagation happen asynchronously in parallel with Pod deletion, a short `PreStop` `sleep` (e.g., 5-15s) prevents in-flight requests from hitting a closing socket before `SIGTERM` arrives.
- **Lifecycle Hook Test Targets**:
  1. Verify a failing `PostStart` `exec` handler prevents the container from reaching `Running` and records a `FailedPostStartHook` Event.
  2. Verify `PreStop` runs to completion before `SIGTERM` is delivered to container PID 1 on `kubectl delete pod`.
  3. Verify `PreStop` execution time is deducted from `terminationGracePeriodSeconds` (a `PreStop` exceeding `terminationGracePeriodSeconds` results in forced termination shortly after the grace window).
  4. Verify a `PreStop` `sleep` handler works cleanly in a minimal/distroless container image with no shell binary.
- **Primary Source**: Kubernetes Documentation, _Container Lifecycle Hooks_ -- https://kubernetes.io/docs/concepts/containers/container-lifecycle-hooks/
