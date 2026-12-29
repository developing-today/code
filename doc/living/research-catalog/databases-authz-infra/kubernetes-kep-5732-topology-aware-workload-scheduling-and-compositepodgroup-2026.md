# Kubernetes `v1.38` KEP-5732 Topology-Aware Workload Scheduling & `CompositePodGroup` (2026)

- **Slug**: `kubernetes-kep-5732-topology-aware-workload-scheduling-and-compositepodgroup-2026`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b063`
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Starter: Kubernetes v1.38 `CompositePodGroup` & Topology Constraints for `Fleet`](./k8s-138-compositepodgroup-topology-constraints-for-fleet-starter.md)
  - [Kubernetes `v1.37` DRA `PodGroup` Workload Claims & Kueue Gang Scheduling (2026)](./kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026.md)

## Executive Summary

With **Kubernetes `v1.38`** (announced December 17, 2026), the entire **Workload-Aware Scheduling (WAS)** core reached **Beta** for the first time: **KEP-5732 Topology-Aware Workload Scheduling** (`TopologyAwareWorkloadScheduling`) and the **`CompositePodGroup`** API (`scheduling.k8s.io/v1beta1`, behind the `CompositePodGroup` feature gate) join gang scheduling and workload-aware preemption from `v1.37` ([Kubernetes v1.38 WAS Blog](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/), [KEP-5732](https://www.kubernetes.dev/resources/keps/5732/), [Topology-Aware Workload Scheduling Docs](https://kubernetes.io/docs/concepts/workloads/workload-api/topology-aware-scheduling/)).

Key architectural advances:

1. **Three-Phase In-Scheduler Placement (`PlacementGeneratePlugin` & `PlacementScorePlugin`)**: Extends `kube-scheduler` to generate candidate topology domains (subsets of nodes sharing a node label such as rack or NVLink domain), filter pod-level feasibility, and score/select placements in `$O(	ext{\#pods} 	imes 	ext{\#nodes})$` time without exhaustively evaluating every node subset ([KEP-5732](https://www.kubernetes.dev/resources/keps/5732/)).
2. **Multi-Level Topology via `CompositePodGroup`**: Supports hierarchical constraints (e.g., a root `CompositePodGroup` pinned to `topology.example.com/zone` subdividing its candidate nodes by `topology.example.com/rack` for child `workers` and `driver` `PodGroup`s), enforced with a `scheduling.k8s.io/compositepodgroup-protection` finalizer for bottom-up deletion ([Topology-Aware Scheduling Docs](https://kubernetes.io/docs/concepts/workloads/workload-api/topology-aware-scheduling/), [Kubernetes v1.38 WAS Blog](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/)).
3. **Unified Controller Authoring (`workloadbuilder` Go Library)**: Compiles `Workload`, `PodGroup`, and `CompositePodGroup` to `scheduling.k8s.io/v1beta1`, validates hierarchy depth/size/priority rules identically to `kube-apiserver`, supports update-time immutability checks (`ValidationInput.OldRoot`), and generates UID-deterministic names (`GenerateWorkloadName`, `GeneratePodGroupName`) ([Kubernetes v1.38 WAS Blog](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/)).

## Architecture & Scheduling Semantics

### Placement Flow & Workload-Aware Preemption (WAP)

- **Candidate Subdivision**: When scheduling a `CompositePodGroup` tree, `kube-scheduler` first picks a parent domain (e.g., `zone-1` containing `node-a`, `node-b`, `node-c`) and restricts child `PodGroup` candidate placements to subsets within that parent domain (e.g., by `rack`). If an ancestor `CompositePodGroup` cannot be scheduled, descendant groups that could fit individually are **not** bound and are marked `Unschedulable` naming the failed ancestor ([Kubernetes v1.38 WAS Blog](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/)).
- **Topology-Aware Preemption**: WAP invokes the placement algorithm as a callback so preemption only evicts victims blocking the _entire_ `PodGroup` from landing inside a single feasible topology domain, preferring cheaper victims and reprieving unnecessary evictions ([KEP-5732](https://www.kubernetes.dev/resources/keps/5732/), [Topology-Aware Scheduling Docs](https://kubernetes.io/docs/concepts/workloads/workload-api/topology-aware-scheduling/)).
- **Clear Boundary with Kueue**: KEP-5732 explicitly states it is a **non-goal** to replace Kueue's cluster-wide queueing, fairness, or resource quotas—it owns single-workload in-scheduler placement only, and does not auto-discover physical network topology (requiring external node labels).

## Design Trade-Offs

| Capability                                 | Pod Anti-/Affinity (`podAffinity`)  | KEP-5732 `PodGroup` + `CompositePodGroup` (`v1.38`) | External Gang Scheduler (Volcano / Custom) |
| ------------------------------------------ | ----------------------------------- | --------------------------------------------------- | ------------------------------------------ |
| All-or-Nothing Domain Fit                  | No (pod-by-pod; prone to deadlocks) | Yes (group placement + topology-aware preemption)   | Yes (custom CRDs, non-standard API)        |
| Multi-Level Hierarchy (Zone → Rack → Host) | Clumsy / exponential                | Native (`CompositePodGroup` tree)                   | Limited / vendor-specific                  |
| Default State in `v1.38`                   | GA                                  | Beta (**disabled by default** behind feature gates) | External install                           |
| `schedulingConstraints` Mutability         | N/A                                 | **Immutable** (recreate `PodGroup` to change)       | Varies                                     |

## Failure Modes & Mitigations

1. **Unlabeled Nodes Silently Excluded**: Nodes missing the target topology label (or with an empty value) belong to **no** topology domain and will never host pods in that `PodGroup` ([Topology-Aware Scheduling Docs](https://kubernetes.io/docs/concepts/workloads/workload-api/topology-aware-scheduling/)). Enforce node-label completeness via Talos machine configs or admission policies.
2. **Feature-Gate Downgrade Silent Field Drop**: Disabling `TopologyAwareWorkloadScheduling` drops `spec.schedulingConstraints` on new `PodGroup` creations without clearing existing stored objects ([KEP-5732](https://www.kubernetes.dev/resources/keps/5732/)). Never toggle the gate off mid-rollout on clusters running topology-pinned GPU jobs.
3. **Immutable Constraints & Suspended Jobs**: Changing `schedulingConstraints` requires recreating the `PodGroup`. Note that in `v1.38`, suspending a `Job` deletes its owned `PodGroup` while keeping the `Workload`, and resuming creates a fresh `PodGroup` ([Kubernetes v1.38 WAS Blog](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/)).
4. **Elastic Scale-Up Pinning**: Adding new pods to an already-scheduled `PodGroup` forces them into the _same_ topology domain; if that rack/host is full, the new pods remain `Pending` even if other racks are free.

## Relevance to `developing-today/code` (`Fleet`, Homelab, GPU / Distributed DBs)

- **`Fleet` Multi-GPU / ComfyUI & Distributed Compute**: Use `CompositePodGroup` (e.g., `topology.kubernetes.io/zone` → `fleet.developing.today/rack` or NVLink/NUMA domain) alongside Kueue admission and `v1.37` DRA `ResourceClaim`s so multi-pod GPU or distributed jobs land co-located without stranding half a gang across racks.
- **Custom Controllers**: Embed the upstream `workloadbuilder` Go library directly in any `Fleet` or `Launchpad` workload operator so hierarchy validation errors surface at admission time on the operator's own field paths.

## Epistemic Classification

- **Verified Facts**: Kubernetes `v1.38` Beta graduation of `TopologyAwareWorkloadScheduling` (KEP-5732) and `CompositePodGroup` (`scheduling.k8s.io/v1beta1`, disabled by default), `PlacementGeneratePlugin`/`PlacementScorePlugin`, `scheduling.k8s.io/compositepodgroup-protection` finalizer, `workloadbuilder` APIs, `O(#pods * #nodes)` complexity, and immutable `schedulingConstraints` verified directly from [kubernetes.io blog (Dec 17, 2026)](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/), [KEP-5732](https://www.kubernetes.dev/resources/keps/5732/), and [kubernetes.io docs](https://kubernetes.io/docs/concepts/workloads/workload-api/topology-aware-scheduling/).
- **Speculation / Open Questions**: Exact Kubernetes release (`v1.39` vs. `v1.40`) when `TopologyAwareWorkloadScheduling` and `CompositePodGroup` will become Beta-enabled-by-default or GA.

## Primary Citations

- [Kubernetes v1.38: Workload-Aware Scheduling Core Is Now Beta — Kubernetes Blog (Dec 17, 2026)](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/)
- [KEP-5732: Topology-Aware Workload Scheduling — Kubernetes Enhancements](https://www.kubernetes.dev/resources/keps/5732/)
- [Topology-Aware Workload Scheduling — Kubernetes Docs](https://kubernetes.io/docs/concepts/workloads/workload-api/topology-aware-scheduling/)
