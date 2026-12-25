# Research Supplement: Kubernetes KEP-2400 -- Node Memory Swap Support

- **Track / Cells**: Track F (`F604-F606`)
- **Batch**: `21513-b456` (`code-producer-seat`)
- **Primary Source**: Kubernetes SIG Node, "KEP-2400: Node memory swap support" ([GitHub KEP-2400](https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/2400-node-swap/README.md))
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation and Design Goals

Historically, kubelet refused to start on nodes with swap enabled (`--fail-swap-on=true`). KEP-2400 introduces controlled, opt-in node swap support for Linux worker nodes to improve node stability under memory pressure, allow long-running workloads to swap out cold startup pages, and better support low-footprint, virtualization, and fast-storage environments.

- **Default safety**: `--fail-swap-on=true` remains the default so existing clusters do not silently change behavior.
- **Opt-in activation**: Administrators provision swap on worker nodes, enable the `NodeSwap` feature gate on kubelet, set `--fail-swap-on=false` (`failSwapOn: false`), and configure `memorySwap.swapBehavior` in `KubeletConfiguration`.
- **cgroup v2 requirement**: Starting in Beta (Kubernetes 1.28+), swap support requires **cgroup v2**; kubelet fails at startup if swap is configured with cgroup v1.

## 2. Swap Behavior Modes and `LimitedSwap` Calculation

`MemorySwapConfiguration.SwapBehavior` exposes two primary modes:

1. **`NoSwap` (default when unspecified)**:
   - Kubelet starts on a swap-enabled host, allowing host/system processes to use swap, while directing the CRI to allocate **0 swap** to Kubernetes workloads.
2. **`LimitedSwap`**:
   - Permits **Burstable** QoS pods to use a bounded share of node swap while keeping Guaranteed and BestEffort pods at 0 swap (a container with `memory request == memory limit` has `ContainerMemoryProportion = 0`).
   - **Auto-calculated per-container limit**:
     - Reserve swap proportionally for system-critical daemons, yielding `TotalPodsSwapAvailable` for Burstable QoS pods.
     - Compute `ContainerMemoryProportion = container_memory_request / total_node_physical_memory`.
     - Allocate each container a swap limit proportional to `ContainerMemoryProportion` scaled by available swap, preventing any single workload from exhausting node swap.

## 3. CRI Plumbing and Observability

- **CRI / cgroup enforcement**: Kubelet passes the calculated swap allocation to the container runtime via CRI, which writes the corresponding cgroup v2 `memory.swap.max` settings for the container.
- **Observability**: KEP-2400 adds swap usage and capacity metrics to kubelet's `/stats/summary` API and `/metrics/resource` Prometheus endpoint (backed by cAdvisor machine swap capacity metrics) so operators can monitor swap pressure and eviction behavior.

## 4. Verification Checklist for Integrator Review

- Verify that `https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/2400-node-swap/README.md` resolves to SIG Node KEP-2400.
- Confirm `NodeSwap`, `NoSwap` vs `LimitedSwap`, cgroup v2 enforcement, Burstable QoS proportional calculation, and `/stats/summary` / `/metrics/resource` reporting match KEP-2400.
