# Track F Supplement (F94-F96): Kubernetes Native Sidecar Containers (initContainers + restartPolicy: Always)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Kubernetes, Containers & Cloud Infrastructure) -- `F94`, `F95`, `F96`
- **Created**: 2026-12-12T18:04:00Z

## 1. Scope & Motivation

Running service-mesh proxies, log forwarders, or database auth proxies as
ordinary peers in `spec.containers` historically caused three recurring
production bugs: race conditions where the main app started before the proxy
was ready, premature proxy termination before the main app finished draining,
and Kubernetes `Job` Pods hanging forever because sidecars never exited.
Kubernetes native sidecar containers -- enabled by default in v1.29 and
**Stable since Kubernetes v1.33** -- resolve all three at the kubelet level.

## 2. Declaration & Startup Ordering (`F94`)

- **Init Container with `restartPolicy: Always`**: A native sidecar is declared
  inside `spec.initContainers` with container-level `restartPolicy: Always`.
- **Sequential Startup Guarantee**:
  1. Kubelet starts entries in `spec.initContainers` in declared order.
  2. Unlike regular init containers (which must exit `0` before the next
     container starts), kubelet proceeds to the next init container (and then
     `spec.containers`) as soon as a native sidecar reaches `started: true`
     (either process running with no `startupProbe`, or `startupProbe` passing).
  3. Because the sidecar has `restartPolicy: Always`, kubelet restarts it
     independently if it crashes without restarting the main application
     container.

## 3. Readiness, Reverse Shutdown & `Job` Completion (`F95`)

| Lifecycle Phase                 | Legacy `spec.containers` Sidecar                                            | Native Sidecar (`initContainers` + `restartPolicy: Always`)                                                                                       |
| ------------------------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Pod Startup**                 | Starts concurrently with main app (network/proxy race conditions)           | Starts strictly **before** main app and subsequent init containers (gated by `startupProbe`)                                                      |
| **Pod Readiness**               | Contributes to Pod Ready state                                              | Optional `readinessProbe` on the sidecar also gates overall Pod Ready state                                                                       |
| **Pod Termination**             | Receives `SIGTERM` simultaneously with main app (dropped outbound requests) | Kubelet **postpones** sidecar termination until all main containers have fully stopped, then shuts sidecars down in **reverse declaration order** |
| **Kubernetes `Job` Completion** | Sidecar keeps Pod running indefinitely unless killed by wrapper scripts     | Native sidecars **do not block `Job` completion**; kubelet terminates them automatically once main containers exit                                |

## 4. Operational Migration Checklist (`F96`)

- **Define a `startupProbe` on Network Proxies**: Without a `startupProbe`,
  kubelet marks the sidecar started as soon as its process spawns (before the
  listening socket is bound). Always pair `restartPolicy: Always` with a real
  `startupProbe` (e.g., HTTP `/ready` or TCP port check).
- **Order Multiple Sidecars Deliberately**: Place foundational infrastructure
  sidecars (such as service-mesh or secret-sync proxies) earlier in
  `spec.initContainers` so they start first and shut down last.

## 5. Primary References

- Kubernetes Documentation -- Sidecar Containers (Stable since v1.33):
  https://kubernetes.io/docs/concepts/workloads/pods/sidecar-containers/
  | Lifecycle Phase | Legacy `spec.containers` Sidecar | Native Sidecar (`initContainers` + `restartPolicy: Always`) |
  | --- | --- | --- |
  | **Pod Startup** | Starts concurrently with main app (network/proxy race conditions) | Starts strictly **before** main app and subsequent init containers (gated by `startupProbe`) |
  | **Pod Readiness** | Contributes to Pod Ready state | Optional `readinessProbe` on the sidecar also gates overall Pod Ready state |
  | **Pod Termination** | Receives `SIGTERM` simultaneously with main app (dropped outbound requests) | Kubelet **postpones** sidecar termination until all main containers have fully stopped, then shuts sidecars down in **reverse declaration order** |
  | **Kubernetes `Job` Completion** | Sidecar keeps Pod running indefinitely unless killed by wrapper scripts | Native sidecars **do not block `Job` completion**; kubelet terminates them automatically once main containers exit |
