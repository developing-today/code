# Research Supplement: Kubernetes KEP-2570 -- Memory QoS with cgroups v2

- **Batch / Cells**: `21513-b639` (Track F: `F844-F846`)
- **Primary Sources**:
  - Kubernetes SIG Node, _KEP-2570: Support Memory QoS with cgroups v2_ -- https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/2570-memory-qos/README.md
  - Kubernetes Blog, _Kubernetes v1.37: Memory QoS Graduates to Beta_ (Sep 2026) -- https://kubernetes.io/blog/2026/09/14/kubernetes-v1-37-memory-qos-graduates-to-beta/
  - Kubernetes Blog, _Kubernetes v1.36: Tiered Memory Protection with Memory QoS_ (Apr 2026) -- https://kubernetes.io/blog/2026/04/29/kubernetes-v1-36-memory-qos-tiered-protection/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Motivation and cgroup v2 Memory Knobs

Prior to KEP-2570, Kubernetes propagated container `limits.memory` to `memory.max` (hard OOM-kill boundary) but did not propagate `requests.memory` into the Linux kernel memory controller. KEP-2570 leverages four cgroup v2 interfaces on Linux nodes:

- **`memory.min`**: Hard protection floor; memory below this boundary is never reclaimed by the kernel (triggers OOM killer if system-wide protected memory cannot be satisfied).
- **`memory.low`**: Soft/best-effort reclaim protection; kernel avoids reclaiming below this threshold unless no unprotected memory is available.
- **`memory.high`**: Throttling threshold; processes exceeding `memory.high` are throttled and pushed into direct reclaim rather than immediately OOM-killed. Set at the **container** cgroup level (not pod level) so one container's spike does not throttle sibling containers.
- **`memory.max`**: Existing hard memory limit (`limits.memory`).

## 2. QoS Class Mapping and Beta (v1.37) Opt-In Controls

In Kubernetes v1.37, `MemoryQoS` graduated to **Beta (enabled by default)** while keeping both kubelet policy knobs opt-in by default so upgrades do not unexpectedly throttle existing workloads:

- **`memoryThrottlingFactor`** (default: `null` = no `memory.high` throttling; e.g., `0.9` when enabled): Computes container `memory.high` as:
  `floor[(requests.memory + memoryThrottlingFactor * (limit_or_allocatable - requests.memory)) / pageSize] * pageSize`
- **`memoryReservationPolicy`** (default: `None`; opt-in: `TieredReservation`):
  - **Guaranteed Pods** (`requests == limits`): `memory.min = requests.memory` (hard protection), `memory.max = limits.memory`, `memory.high` unset (not overcommitted).
  - **Burstable Pods**: `memory.low = requests.memory` (soft protection), `memory.high` computed via throttling formula when enabled, `memory.max = limits.memory` (if specified).
  - **BestEffort Pods**: No `memory.min`/`memory.low` floor; `memory.high` computed against node allocatable memory when throttling is enabled.

## 3. Prerequisites and Kernel Hazards

- **Linux cgroup v2 only**: Requires `cgroup2fs` and a cgroup v2-capable runtime (`containerd 1.6+` or `CRI-O 1.22+`).
- **Kernel >= 5.9**: Earlier kernels suffer from a `memory.high` reclaim livelock where allocating processes hang indefinitely instead of progressing to OOM; starting in v1.36, kubelet logs a warning on affected kernels.

## 4. Operational Checklist

- Verify `cgroup2fs` and Linux kernel `>= 5.9` across target node pools before enabling `memoryThrottlingFactor` or `memoryReservationPolicy: TieredReservation`.
- Roll out kubelet Memory QoS configuration per node pool and monitor kubelet `memory.min` / `memory.low` reservation metrics and container `memory.events` (`high` / `oom_kill`) counters.
