# Research Supplement: Kubernetes Node Memory Swap Support (`LimitedSwap` and cgroup v2, KEP-2400)

- **Batch**: `21513-b274`
- **Track / Cells**: Track F (`F361`-`F363`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Architectural Overview

Historically, kubelet refused to start on Linux nodes with swap enabled (`failSwapOn: true`) because unbounded swap usage made memory pressure, eviction thresholds, and scheduler bin-packing unpredictable. KEP-2400 introduces opt-in Linux swap support in kubelet (Beta in Kubernetes 1.28, refined through Kubernetes 1.32) backed exclusively by **Linux cgroup v2** (`memory.swap.max`).

Swap participation is configured via kubelet configuration fields:

- `failSwapOn: false` -- allows kubelet to start when swap is active on the host.
- `memorySwap.swapBehavior` -- selects node-wide workload swap policy (`NoSwap` or `LimitedSwap`).

## 2. Swap Behavior Modes (`NoSwap` vs `LimitedSwap`)

| Mode               | Workload Swap Access                                                             | Intended Use Case                                                                                                |
| ------------------ | -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `NoSwap` (default) | Kubernetes workloads cannot use swap (`memory.swap.max=0` for pods).             | System daemons outside Kubernetes (such as host agents) may use swap while pod memory stays strictly RAM-backed. |
| `LimitedSwap`      | Eligible Burstable QoS pods may use bounded swap proportional to memory request. | Improved node memory utilization and reduced OOM kills under transient bursts on cgroup v2 nodes.                |

### `LimitedSwap` Eligibility and Allocation Formula

1. **QoS Class Restriction**: Only **Burstable** QoS pods are eligible for swap. Guaranteed and BestEffort pods cannot use swap under `LimitedSwap`.
2. **Priority Exclusion**: High-priority pods are excluded from swap access to protect latency-sensitive system and critical workloads.
3. **Per-Container Opt-Out**: Within a Burstable pod, any container that sets `resources.requests.memory == resources.limits.memory` opts out of swap usage.
4. **Proportional Quota**: Swap allocation for eligible containers is proportional to the container's memory request relative to total node memory, and kubelet enforces the resulting bound by configuring `memory.swap.max` through the Container Runtime Interface (CRI).

## 3. Kernel, cgroup v2, and Volume Constraints

- **cgroup v2 Required**: Swap support requires Linux cgroup v2; cgroup v1 has been unsupported for Kubernetes swap since v1.28.
- **Memory-Backed Volumes (`tmpfs`)**: When supported by the host kernel, kubelet mounts `tmpfs`-backed volumes (such as `emptyDir` with `medium: Memory`) with the `noswap` mount option so memory-backed ephemeral volumes do not silently spill sensitive or latency-critical data to disk swap.
- **Control-Plane Guidance**: Control-plane nodes are recommended to run without swap enabled, and host system slices can explicitly set `memory.swap.max=0` to prevent critical daemons from swapping.
- **Observability**: cAdvisor exposes node swap capacity via `machine_swap_bytes` alongside existing cgroup v2 memory and swap metrics.

## 4. Integration Considerations for `developing-today/code`

- **Node Pre-Flight Audits**: Cluster validators checking node readiness should assert cgroup v2 hierarchy availability before allowing `memorySwap.swapBehavior: LimitedSwap`.
- **Workload Classification**: Latency-sensitive services deployed alongside Burstable batch jobs should declare Guaranteed QoS (or equal memory request and limit on specific containers) to ensure deterministic RAM residency.
- **Volume Hygiene**: Any workload storing ephemeral runtime state in `emptyDir` (`medium: Memory`) should verify kernel support for `tmpfs` `noswap` on nodes where swap is enabled.

## 5. Primary Sources

- [Kubernetes Blog: Linux Swap Improvements (Kubernetes 1.32)](https://kubernetes.io/blog/2025/03/25/swap-linux-improvements/)
- [Kubernetes Blog: Kubernetes 1.28 Beta Support for Swap on Linux](https://kubernetes.io/blog/2023/08/24/swap-linux-beta/)
