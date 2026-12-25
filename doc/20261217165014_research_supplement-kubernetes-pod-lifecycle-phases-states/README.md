# Kubernetes Pod Lifecycle: Phases, Container States, and Termination

- **Track / Cells**: Track F (`F406`, `F407`, `F408`)
- **Batch**: `21513-b307`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://kubernetes.io/docs/concepts/workloads/pods/pod-lifecycle/

## Pod Phases (`status.phase`)

Pods are ephemeral objects assigned a unique UID and scheduled once to a node; they are never rescheduled after node loss. `status.phase` provides a high-level summary with five values:

| Phase       | Meaning                                                                                                                      |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `Pending`   | Accepted by the cluster, but one or more containers are not yet set up and ready (includes scheduling wait and image pulls). |
| `Running`   | Bound to a node and all containers created; at least one container is running, starting, or restarting.                      |
| `Succeeded` | All containers terminated with exit code `0` and will not be restarted.                                                      |
| `Failed`    | All containers terminated, at least one exited non-zero or was terminated by the system, and it will not be restarted.       |
| `Unknown`   | Pod state cannot be obtained, typically due to communication loss with the node.                                             |

If a node dies or disconnects from the cluster, Kubernetes applies a policy that transitions Pods on the lost node to `Failed` after the timeout period.

## Container States (`status.containerStatuses[].state`)

Each container inside a Pod is tracked in one of three states (inspectable via `kubectl describe pod <name>`):

- **`Waiting`**: Container is not yet running (e.g., pulling images, waiting for volumes/init containers, or in `CrashLoopBackOff`).
- **`Running`**: Container is executing without issues; if a `postStart` lifecycle hook was configured, it has already completed.
- **`Terminated`**: Container ran to completion or failed; records `reason`, `exitCode`, `startedAt`, and `finishedAt`. If a `preStop` hook is configured, it runs before entering `Terminated`.

## Restart Policies and Probes

- **Pod `restartPolicy`**: `Always` (default), `OnFailure`, or `Never`. Applies to app containers and regular init containers (init containers failing with a non-zero exit are restarted by kubelet when `restartPolicy` is `Always` or `OnFailure`).
- **Container `restartPolicyRules`**: Ordered exit-code rules (`exitCodes` condition -> `Restart` action) evaluated on container exit; first match wins, falling back to the container's configured `restartPolicy`.
- **Health probes**:
  - `startupProbe`: Delays `livenessProbe` and `readinessProbe` until initial startup succeeds; failure kills the container subject to `restartPolicy`.
  - `livenessProbe`: Failure kills and restarts the container per `restartPolicy` (defaults to `Success` if omitted).
  - `readinessProbe`: Failure removes the Pod from Service endpoints without killing the container.

## Termination Semantics

1. **Graceful termination**: Upon deletion, kubelet executes any `preStop` hook and sends `SIGTERM` to container main processes, waiting up to `terminationGracePeriodSeconds` (default `30s`). If processes remain after the grace period expires, the container runtime sends `SIGKILL` (commonly reported as exit code `137`) and cleans up the pause container if present.
2. **Fast termination (`RestartAllContainers`)**: When a `RestartAllContainers` action triggers, kubelet terminates all running containers immediately **without** waiting for `terminationGracePeriodSeconds` and **without** executing `preStop` hooks.
   | Phase | Meaning |
   | --- | --- |
   | `Pending` | Accepted by the cluster, but one or more containers are not yet set up and ready (includes scheduling wait and image pulls). |
   | `Running` | Bound to a node and all containers created; at least one container is running, starting, or restarting. |
   | `Succeeded` | All containers terminated with exit code `0` and will not be restarted. |
   | `Failed` | All containers terminated, at least one exited non-zero or was terminated by the system, and it will not be restarted. |
   | `Unknown` | Pod state cannot be obtained, typically due to communication loss with the node. |
