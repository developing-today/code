# Track F Supplement (F106-F108): Kubernetes In-Place Pod Vertical Scaling & Container resizePolicy

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Containers, Orchestration & Cloud Infrastructure) -- `F106`, `F107`, `F108`
- **Created**: 2026-12-12T22:45:00Z

## 1. Scope & Motivation

Historically, changing CPU or memory `requests`/`limits` on a Kubernetes Pod
required recreating the Pod, disrupting stateful workloads, dropping active
connections, and triggering cold-start cache rebuilds. Kubernetes **In-Place
Pod Vertical Scaling** (`InPlacePodVerticalScaling`) makes container CPU and
memory resources mutable via the Pod `resize` subresource so kubelet can adjust
cgroups live without evicting or restarting the Pod whenever the workload
supports it.

## 2. Resource State Model & `resizePolicy` (`F106`)

| Pod Field / Policy                                   | Role & Semantics                                                                                                                    |
| ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| **`spec.containers[*].resources`**                   | Mutable **desired** CPU and memory requests/limits, updated via `--subresource=resize` (`kubectl patch`/`apply`/`edit`)             |
| **`status.containerStatuses[*].resources`**          | **Actual** resources currently applied to the running container by kubelet (primary field for monitoring/validation)                |
| **`status.containerStatuses[*].allocatedResources`** | Resources confirmed as allocated by kubelet for internal node scheduling logic                                                      |
| **`resizePolicy: NotRequired` (default)**            | Kubelet applies the resource change to the running container without restarting it                                                  |
| **`resizePolicy: RestartContainer`**                 | Kubelet restarts the container to apply new resource values (common for memory-bound runtimes like JVMs that size heaps at startup) |

- **Combined CPU + Memory Edits**: If a container sets `NotRequired` for CPU
  and `RestartContainer` for memory, changing CPU alone resizes in place
  (`restartCount` stays `0`), whereas changing memory alone -- or changing both
  CPU and memory simultaneously -- triggers a container restart.
- **`restartPolicy: Never` Rule**: If a Pod's overall `spec.restartPolicy` is
  `Never`, every container's `resizePolicy` MUST be `NotRequired` for all
  resources.

## 3. Hard Limitations & Node Constraints (`F107`)

- **Resource Scope**: Only `cpu` and `memory` can be resized, and once set,
  requests/limits cannot be removed entirely (only modified to new values).
- **Memory Limit Decreases**: Memory **limits** cannot be decreased in place
  unless memory `resizePolicy` is `RestartContainer` (memory requests can
  generally be decreased, except for Pods utilizing swap memory, which also
  require `RestartContainer`).
- **Unsupported Targets**: Non-restartable init containers, ephemeral
  containers, Windows Pods, and Pods managed by static CPU or Memory manager
  policies do not support in-place resize (restartable sidecar containers _are_
  supported).

## 4. Operational Rollout Guidance (`F108`)

- **Verify Actual vs Desired**: Automation and autoscalers should watch
  `status.containerStatuses[*].resources` (not just `spec`) to confirm kubelet
  completed the cgroup resize on the node, especially under tight node
  capacity where a resize may remain deferred.

## 5. Primary References

- Kubernetes Documentation -- Resize CPU and Memory Resources Assigned to Containers:
  https://kubernetes.io/docs/tasks/configure-pod-container/resize-container-resources/
