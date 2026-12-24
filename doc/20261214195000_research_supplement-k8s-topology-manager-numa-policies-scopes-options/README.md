# Research Supplement: Kubernetes Topology Manager -- NUMA Policies, Scopes & Options

- **Batch**: `21513-b172` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F226`-`F228`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Kubernetes Documentation: Control Topology Management Policies on a Node](https://kubernetes.io/docs/tasks/administer-cluster/topology-manager/) and [Use Pod-Level Resources with kubelet Resource Managers](https://kubernetes.io/docs/tutorials/cluster-management/use-pod-level-resource-managers/), detailing how kubelet's Topology Manager coordinates NUMA alignment across Hint Providers (CPU Manager, Memory Manager, Device Plugins), its four admission policies, `container` vs `pod` scope, and known operational limits.

## 2. Four Policies & Hint-Provider Admission (`F226`)

- **Coordinated NUMA alignment**: Topology Manager collects topology hints from Hint Providers for requested resources (across all QoS classes), computes candidate NUMA node masks, and evaluates them against `--topology-manager-policy` (`topologyManagerPolicy` in `KubeletConfiguration`):
  - `none` (default): Performs no topology alignment.
  - `best-effort`: Stores the preferred NUMA affinity if available, but admits the Pod even if preferred affinity cannot be satisfied.
  - `restricted`: Admits the Pod only if resources can be allocated on the minimum number of NUMA nodes required; otherwise rejects the Pod with a `TopologyAffinityError`.
  - `single-numa-node`: Admits the Pod only if all requested resources can be aligned on a **single** NUMA node; otherwise rejects with `TopologyAffinityError`.

## 3. Scopes (`container` vs `pod`) & Policy Options (`F227`)

- **Scope selection (`topologyManagerScope`)**: Configured at kubelet startup to either `container` (default; aligns each container independently) or `pod` (groups all containers in a Pod together onto a shared NUMA alignment, computing total demand via the effective requests/limits formula).
- **GA policy options (under `TopologyManagerPolicyOptions`, enabled by default)**:
  - `prefer-closest-numa-nodes` (GA in Kubernetes 1.32): When a workload spans multiple NUMA nodes, favors NUMA nodes with the shortest inter-node distance instead of arbitrary minimum-count subsets.
  - `max-allowable-numa-nodes` (GA in Kubernetes 1.35): Controls the NUMA-node enumeration ceiling (maturity-grouped feature gates `TopologyManagerPolicyBetaOptions` default enabled and `TopologyManagerPolicyAlphaOptions` default disabled govern non-GA options).

## 4. Known Operational Limitations (`F228`)

- **Default 8-NUMA-node ceiling**: By default, Topology Manager allows a maximum of **8 NUMA nodes** per host to avoid exponential state explosion when enumerating NUMA affinity bitmasks (configurable via `max-allowable-numa-nodes`).
- **Scheduler non-awareness**: The default `kube-scheduler` is not NUMA-topology-aware; a Pod may be scheduled onto a node with sufficient aggregate CPU/memory and then immediately fail kubelet admission with `TopologyAffinityError`. Controllers or external loops are needed to redeploy rejected Pods or pair Topology Manager with topology-aware scheduling plugins.

## 5. Actionable Engineering Takeaways

1. **Pair `topologyManagerPolicy: "single-numa-node"` with `cpuManagerPolicy: "static"` and `memoryManagerPolicy: "Static"` for DPDK/ML/HFT workloads**: Guarantees CPU cores, memory pages, and PCIe devices share the same NUMA socket.
2. **Use `topologyManagerScope: "pod"` when tightly coupled sidecars and app containers share IPC/memory**: Prevents kubelet from splitting containers of the same Pod across remote NUMA sockets.
3. **Monitor for `TopologyAffinityError` Pod rejections and plan scheduler integration**: Because default scheduling ignores NUMA fragmentation, strict policies require ReplicaSets/Deployments or NUMA-aware scheduler plugins to recover cleanly.

## 6. References

- [Kubernetes Documentation: Control Topology Management Policies on a Node](https://kubernetes.io/docs/tasks/administer-cluster/topology-manager/)
- [Kubernetes Documentation: Use Pod-Level Resources with kubelet Resource Managers](https://kubernetes.io/docs/tutorials/cluster-management/use-pod-level-resource-managers/)
