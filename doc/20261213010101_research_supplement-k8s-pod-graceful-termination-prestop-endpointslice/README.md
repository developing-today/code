# Track F Supplement (F112-F114): Kubernetes Pod Graceful Termination -- preStop, SIGTERM & EndpointSlice Races

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Kubernetes, Containers, Scheduling & Runtime) -- `F112`, `F113`, `F114`
- **Created**: 2026-12-13T01:01:00Z

## 1. Scope & Motivation

During rolling updates or scale-downs, HTTP and gRPC services frequently return
intermittent `502`/`503` or connection-reset errors even when applications
handle `SIGTERM` cleanly. The root cause is that **Pod termination on the
kubelet** and **EndpointSlice / kube-proxy / ingress removal** proceed
asynchronously in parallel once a Pod enters `Terminating`.

## 2. Pod Termination Sequence & `terminationGracePeriodSeconds` (`F112`)

| Stage                            | Actor                                                      | Key Timing / Behavior                                                                                                                                |
| -------------------------------- | ---------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Deletion Marked**           | API Server                                                 | Sets `deletionTimestamp` and starts the `terminationGracePeriodSeconds` clock (default `30s`)                                                        |
| **2. Parallel Endpoint Removal** | EndpointSlice controller, kube-proxy, Ingress/Service Mesh | Marks endpoint terminating/unready and updates iptables/IPVS/Envoy tables asynchronously                                                             |
| **3. `preStop` Hook**            | Kubelet                                                    | Runs synchronously **before** sending `SIGTERM` (unless `terminationGracePeriodSeconds == 0`); counts against the same grace-period budget           |
| **4. Stop Signal & `SIGKILL`**   | Kubelet                                                    | Sends `SIGTERM` (or custom `stopSignal`); if `preStop` outlives the grace period, kubelet requests a one-off `2s` extension before forcing `SIGKILL` |

## 3. Solving the EndpointSlice Propagation Race (`F113`)

- **Why `SIGTERM` Alone Drops Traffic**: If an application stops accepting new
  connections immediately on `SIGTERM`, packets already routed by nodes or load
  balancers whose `EndpointSlice` watches have not yet converged hit a closed
  socket.
- **`preStop` Drain Window**: Adding a short `preStop` hook (commonly a 5--15s
  sleep or graceful-drain HTTP call) keeps the application accepting in-flight
  and trailing requests while `kube-proxy` and external load balancers remove
  the Pod from active backends.
- **Budget Math**: Because `terminationGracePeriodSeconds` covers **both**
  `preStop` execution and post-`SIGTERM` request draining, set
  `terminationGracePeriodSeconds > preStop_duration + max_request_drain_time + buffer`.

## 4. Application Signal & Container Hygiene (`F114`)

- **Avoid Shell-Wrapper PID 1**: Use JSON-array `exec` form in container
  `ENTRYPOINT`/`CMD` so PID 1 receives `SIGTERM` directly instead of a `/bin/sh`
  wrapper swallowing signals.
- **Custom Stop Signals**: When running runtimes that expect a signal other
  than `SIGTERM` (such as `SIGQUIT` for graceful NGINX worker drain), configure
  `lifecycle.stopSignal` (or container `STOPSIGNAL`) explicitly.

## 5. Primary References

- Kubernetes Documentation -- Termination of Pods:
  https://kubernetes.io/docs/concepts/workloads/pods/pod-termination/
- Kubernetes Documentation -- Container Lifecycle Hooks (`preStop`, `stopSignal`):
  https://kubernetes.io/docs/concepts/containers/container-lifecycle-hooks/
- Kubernetes Tutorial -- Explore Termination Behavior for Pods And Their Endpoints:
  https://kubernetes.io/docs/tutorials/services/pods-and-endpoint-termination-flow/
