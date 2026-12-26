# Track F Supplement (F73-F75): Kubernetes emptyDir (medium: Memory) -- tmpfs Accounting, sizeLimit & OOM Loops

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Linux, Containers, Kubernetes & Runtime Infrastructure) -- `F73`, `F74`, `F75`
- **Created**: 2026-12-12T10:13:00Z

## 1. Scope & Motivation

Workloads often mount a memory-backed `emptyDir` (`medium: Memory`) for low-
latency scratch files, IPC sockets, or shared caches between sidecars. Because
Kubernetes mounts `medium: Memory` as a Linux `tmpfs` filesystem, its bytes are
charged against container memory cgroups rather than local ephemeral storage --
creating subtle OOM-kill and crash-loop failure modes when `sizeLimit` is
omitted or mis-sized.

## 2. Accounting & Failure-Mode Semantics (`F73`)

| Configuration                                                                      | Accounting Target                                                | Behavior When Exceeded                                                                                                                                    |
| ---------------------------------------------------------------------------------- | ---------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Default `emptyDir` (disk-backed)**                                               | Container / Pod `ephemeral-storage`                              | Kubelet evicts the entire Pod (`Failed` / `Evicted`) when `limits.ephemeral-storage` is exceeded                                                          |
| **`emptyDir` with `medium: Memory`, NO `sizeLimit`**                               | Container cgroup memory (`limits.memory`)                        | Volume can grow up to the Pod's memory limit; exceeding `limits.memory` triggers kernel OOM-killer (exit code `137` / `OOMKilled`)                        |
| **`emptyDir` with `medium: Memory` + `sizeLimit < limits.memory`**                 | Capped at `sizeLimit` by `tmpfs` mount and counted toward memory | Writes past `sizeLimit` return `ENOSPC` (`No space left on device`) before the container hits its memory cgroup limit, avoiding an OOM-kill               |
| **In-Place Memory-Backed Resize (`InPlacePodVerticalScalingMemoryBackedVolumes`)** | Pod `/resize` subresource on `emptyDir.sizeLimit`                | Supported in-place ONLY on **cgroup v2** nodes; rejected as infeasible on cgroup v1 nodes; disk-backed `emptyDir` and PVs cannot be resized via `/resize` |

Primary references:

- Kubernetes Official Docs -- Resource Management for Pods and Containers (`emptyDir` `medium: Memory` accounting): https://kubernetes.io/docs/concepts/configuration/manage-resources-containers/
- Kubernetes Official Docs -- Resize CPU and Memory Resources Assigned to Containers (Memory-Backed Volume Resizing): https://kubernetes.io/docs/tasks/configure-pod-container/resize-container-resources/

## 3. Operational Pitfalls & Crash-Loop Traps (`F74`)

- **Persistent `tmpfs` OOM Crash Loops Across Container Restarts**: An
  `emptyDir` volume lives for the lifetime of the **Pod**, not an individual
  container. If a container fills a `medium: Memory` `emptyDir` and gets
  OOM-killed, the offending files remain in `tmpfs` when the kubelet restarts
  the container -- causing every restart to immediately OOM again unless an
  init/startup cleanup or `sizeLimit` cap prevents it.
- **Unreclaimable `tmpfs` vs. Reclaimable Page Cache**: Unlike clean disk page
  cache, `tmpfs` pages cannot be dropped under memory pressure without swap;
  they behave like anonymous memory inside the cgroup working set.
- **Shared-Memory `/dev/shm` Blind Spots**: Applications that mount a large
  `medium: Memory` `emptyDir` at `/dev/shm` (for browsers, ML workers, or
  PostgreSQL parallel queries) must budget that `sizeLimit` explicitly inside
  `resources.requests.memory` and `resources.limits.memory`.

## 4. Container Storage & Memory Guidelines for ID (`F75`)

1. **Always Set `emptyDir.sizeLimit` Strictly Below `limits.memory` Headroom**:
   Convert accidental scratch-file bloat into a catchable `ENOSPC` error rather
   than a silent `SIGKILL` (`OOMKilled`) and persistent restart loop.
2. **Add `sizeLimit` to Memory Requests & Limits Explicitly**: Budget
   `memory_limit >= app_peak_rss + tmpfs_sizeLimit + safety_margin` so
   `tmpfs` usage never starves application heap.
3. **Prefer Disk-Backed `emptyDir` with `limits.ephemeral-storage` Unless RAM
   Latency Is Proven Necessary**: Reserve `medium: Memory` for small,
   latency-critical scratch buffers or IPC shared memory.
   | Configuration | Accounting Target | Behavior When Exceeded |
   | --- | --- | --- |
   | **Default `emptyDir` (disk-backed)** | Container / Pod `ephemeral-storage` | Kubelet evicts the entire Pod (`Failed` / `Evicted`) when `limits.ephemeral-storage` is exceeded |
   | **`emptyDir` with `medium: Memory`, NO `sizeLimit`** | Container cgroup memory (`limits.memory`) | Volume can grow up to the Pod's memory limit; exceeding `limits.memory` triggers kernel OOM-killer (exit code `137` / `OOMKilled`) |
   | **`emptyDir` with `medium: Memory` + `sizeLimit < limits.memory`** | Capped at `sizeLimit` by `tmpfs` mount and counted toward memory | Writes past `sizeLimit` return `ENOSPC` (`No space left on device`) before the container hits its memory cgroup limit, avoiding an OOM-kill |
   | **In-Place Memory-Backed Resize (`InPlacePodVerticalScalingMemoryBackedVolumes`)** | Pod `/resize` subresource on `emptyDir.sizeLimit` | Supported in-place ONLY on **cgroup v2** nodes; rejected as infeasible on cgroup v1 nodes; disk-backed `emptyDir` and PVs cannot be resized via `/resize` |
