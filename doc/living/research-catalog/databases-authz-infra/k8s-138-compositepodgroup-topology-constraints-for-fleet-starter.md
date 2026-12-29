# Kubernetes `v1.38` `CompositePodGroup` & Topology Constraints for `Fleet`

- **Slug**: `k8s-138-compositepodgroup-topology-constraints-for-fleet-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b063`
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Kubernetes `v1.38` KEP-5732 Topology-Aware Workload Scheduling & `CompositePodGroup` (2026)](./kubernetes-kep-5732-topology-aware-workload-scheduling-and-compositepodgroup-2026.md)
  - [Kubernetes `v1.37` DRA `PodGroup` Workload Claims & Kueue Gang Scheduling (2026)](./kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026.md)

## Executive Summary

With **Kubernetes `v1.38`** (released December 17, 2026), the **Workload-Aware Scheduling (WAS)** core reached **Beta**: **KEP-5732 Topology-Aware Workload Scheduling** (`TopologyAwareWorkloadScheduling`) and the hierarchical **`CompositePodGroup`** API (`scheduling.k8s.io/v1beta1`, behind `CompositePodGroup`) now sit directly inside `kube-scheduler` alongside gang scheduling and workload-aware preemption ([Kubernetes v1.38 WAS Blog](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/), [KEP-5732 README](https://github.com/kubernetes/enhancements/blob/master/keps/sig-scheduling/5732-topology-aware-workload-scheduling/README.md)). For `Fleet`'s multi-GPU, ComfyUI, and distributed-database clusters running on Talos Linux, `CompositePodGroup` replaces brittle `podAffinity` rules and external gang schedulers with native multi-level domain placement (zone -> rack -> NVLink/NUMA host) while leaving cluster-wide queueing, fairness, and quota admission to **Kueue**. Adopting it cleanly requires explicit feature-gate coordination across `kube-apiserver`, `kube-scheduler`, and `kube-controller-manager`, strict node-label completeness, and `workloadbuilder`-backed operator integration.

## Architecture, History & Scheduling Semantics

1. **Evolution from `v1.37` Alpha to `v1.38` Beta**:
   - `v1.37` introduced the `GenericWorkload` / `PodGroup` foundations, DRA `PodGroup` workload claims, and workload-aware preemption (WAP).
   - `v1.38` promoted **Topology-Aware Workload Scheduling (TAS)** and **`CompositePodGroup`** to Beta (both **disabled by default**), added adaptive placement sampling (`percentageOfPlacementsToScore`) to bound scheduling latency on large clusters, populated `status.conditions` (`CompositePodGroupInitiallyScheduled`) on every node in a `CompositePodGroup` hierarchy, and shipped the upstream Go `workloadbuilder` library ([Kubernetes v1.38 WAS Blog](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/), [TAS Concepts](https://kubernetes.io/docs/concepts/workloads/workload-api/topology-aware-scheduling/)).
2. **Three-Phase Placement & Adaptive Scoring**:
   - `PlacementGeneratePlugin` constructs candidate `Placement` domains (subsets of nodes sharing a topology label key) and subdivides parent `CompositePodGroup` domains into child `PodGroup` domains; `PlacementScorePlugin` evaluates feasibility and scores candidate placements in `O(#pods * #nodes)` time ([KEP-5732 README](https://github.com/kubernetes/enhancements/blob/master/keps/sig-scheduling/5732-topology-aware-workload-scheduling/README.md)).
   - By default in `v1.38`, `kube-scheduler` evaluates an adaptive subset of candidate placements rather than exhaustively scoring every domain; clusters requiring exhaustive `v1.37`-style scoring set `percentageOfPlacementsToScore: 100` in `KubeSchedulerConfiguration` (or define a dedicated `exhaustive-placement-scheduler` profile) ([TAS Scheduling-Eviction Docs](https://kubernetes.io/docs/concepts/scheduling-eviction/topology-aware-scheduling/)).
3. **Workload-Aware Preemption (WAP) & Finalizer Hygiene**:
   - When a `PodGroup` or `CompositePodGroup` cannot fit, WAP invokes the placement algorithm as a callback after simulating victim eviction, ensuring preemption only evicts victims that actually unblock the _entire_ group inside one feasible topology domain and reprieving unnecessary evictions ([KEP-5732 README](https://github.com/kubernetes/enhancements/blob/master/keps/sig-scheduling/5732-topology-aware-workload-scheduling/README.md)).
   - `CompositePodGroup` trees carry a `scheduling.k8s.io/compositepodgroup-protection` finalizer enforcing bottom-up deletion, and if an ancestor `CompositePodGroup` fails to schedule, descendant groups are marked `Unschedulable` referencing the failed ancestor rather than binding partial gangs ([Kubernetes v1.38 WAS Blog](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/)).

## Operational Rollout Matrix for `Fleet`

| Rollout Area                          | Exact `v1.38` Configuration / API                                                                       | Required Components                          | Failure Mode if Misconfigured                                                              |
| :------------------------------------ | :------------------------------------------------------------------------------------------------------ | :------------------------------------------- | :----------------------------------------------------------------------------------------- |
| Feature gates                         | `GenericWorkload=true`, `TopologyAwareWorkloadScheduling=true`, `CompositePodGroup=true`                | `kube-apiserver`, `kube-scheduler`           | `kube-apiserver` silently drops `spec.schedulingConstraints` on create without error       |
| Job integration                       | `WorkloadWithJob=true` (depends on `GenericWorkload=true`)                                              | `kube-apiserver`, `kube-controller-manager`  | `Job` `spec.scheduling` fields ignored; no managed `PodGroup` created                      |
| Scheduler config (`v1.37` -> `v1.38`) | Remove `GangScheduling` from `plugins.permit.enabled`; set `percentageOfPlacementsToScore`              | `kube-scheduler`                             | `kube-scheduler` fails to start on upgrade if legacy `GangScheduling` permit entry remains |
| Node topology labels                  | Non-empty `topology.kubernetes.io/zone`, `fleet.developing.today/rack`, `fleet.developing.today/nvlink` | Talos machine configs / node-label admission | Unlabeled or empty-valued nodes belong to _no_ domain and are silently excluded            |
| Operator authoring                    | Upstream `workloadbuilder` (`GenerateWorkloadName`, `GeneratePodGroupName`, `ValidationInput.OldRoot`)  | `Fleet` workload controllers                 | Hierarchy depth/priority or immutability violations surface late instead of at admission   |
| Observability (`v1.38` metrics)       | Migrate `type` label -> `entity` (`pod`, `podgroup`, `compositepodgroup`) on queue metrics              | Prometheus / Grafana dashboards              | Alerts on `scheduler_queued_entities` and `scheduler_queue_incoming_entities_total` break  |

## Trade-Offs, Failure Modes & Performance Benchmarks

- **Clear Division of Labor with Kueue**: KEP-5732 explicitly makes cluster-wide queueing, multi-tenant fairness, hierarchical quotas, and physical network topology auto-discovery **non-goals** ([KEP-5732](https://www.kubernetes.dev/resources/keps/5732/)). `Fleet` should keep **Kueue** for admission queueing/quotas and delegate in-cluster rack/NUMA gang placement to `kube-scheduler` + `CompositePodGroup`.
- **Immutable `schedulingConstraints` & Job Suspend/Resume**: `spec.schedulingConstraints` is strictly immutable after `PodGroup` creation. In `v1.38`, suspending a `Job` deletes its owned `PodGroup` while retaining the parent `Workload`, and resuming synthesizes a fresh `PodGroup`—making suspend/resume the clean mutation path for `Fleet` batch jobs ([Kubernetes v1.38 WAS Blog](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/)).
- **Elastic Scale-Up Pinning**: Adding pods to an already-scheduled `PodGroup` pins those new pods to the originally chosen topology domain; if that rack/host has no remaining GPU or RAM headroom, new pods stay `Pending` even when sibling racks are idle. Use `CompositePodGroup` sub-groups or recreate on scale-tier jumps.
- **Scheduling Latency Controls**: Monitor `scheduler_generated_placements_total`, `scheduler_placement_evaluations_total`, `scheduler_placement_evaluation_duration_seconds`, and `scheduler_podgroup_scheduling_algorithm_duration_seconds` (now carrying a `profile` label). On small 3–16 node homelab clusters, setting `percentageOfPlacementsToScore: 100` ensures optimal packing with negligible latency; on larger multi-rack `Fleet` clusters, keep the adaptive default.

## Cross-Platform, Wasm & Android Implications

- **Server-Side Control Plane Only**: `CompositePodGroup` and KEP-5732 run exclusively inside Linux Kubernetes control planes (`kube-apiserver`/`kube-scheduler`); they do not affect Android APKs or browser Wasm bundles directly.
- **Heterogeneous Arch Clusters (x86-64 + ARM64)**: Because topology constraints filter solely on node labels, `Fleet` clusters mixing Threadripper x86-64 GPU nodes and ARM64 worker nodes must pair `CompositePodGroup` topology labels with `nodeSelector` (`kubernetes.io/arch`) or separate arch-scoped rack labels so a parent domain never spans incompatible ISAs.

## Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`Fleet` (GPU, ComfyUI & Distributed Compute)**: Enable `GenericWorkload`, `TopologyAwareWorkloadScheduling`, `CompositePodGroup`, and `WorkloadWithJob` on staging Talos `v1.38` clusters first; enforce mandatory `zone`/`rack`/`numa` labels via Talos machine configs and Kyverno/CEL admission so no worker is silently excluded. Combine with `v1.37` DRA `PodGroup` workload claims ([companion DRA/Kueue doc](./kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026.md)) for gang-scheduled GPU jobs.
- **`Fleet` Custom Operators**: Adopt upstream Go `workloadbuilder` (`GenerateWorkloadName`, `ValidationInput.OldRoot`) in `Fleet` controllers so invalid `CompositePodGroup` trees fail fast on controller CRD paths rather than stalling silently in `kube-scheduler`.
- **`Super` (Multi-Agent & Distributed Storage Clusters)**: Pin stateful Raft/TiKV/database peer gangs or tightly coupled multi-agent tool pools into explicit failure-domain hierarchies (spread across racks at parent level, co-located within rack/NUMA at worker-group level).
- **`Launchpad` & `id` / `Roc` Build Farms**: Use `CompositePodGroup` + `WorkloadWithJob` for ephemeral multi-node Nix/Rust/Roc CI build gangs where build coordinator and remote builders benefit from same-rack NVMe cache locality.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**:
  - Kubernetes `v1.38` (Dec 17, 2026) promoted `TopologyAwareWorkloadScheduling` (KEP-5732) and `CompositePodGroup` (`scheduling.k8s.io/v1beta1`) to Beta, disabled by default, requiring `GenericWorkload` on `kube-apiserver` and `kube-scheduler` plus `WorkloadWithJob` on `kube-apiserver` and `kube-controller-manager` for `Job` `spec.scheduling` ([Kubernetes v1.38 WAS Blog](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/), [TAS Docs](https://kubernetes.io/docs/concepts/workloads/workload-api/topology-aware-scheduling/)).
  - `v1.38` introduces adaptive placement scoring (`percentageOfPlacementsToScore`), `CompositePodGroupInitiallyScheduled` conditions, `entity` label rename on `scheduler_queued_entities` / `scheduler_queue_incoming_entities_total`, removal of `GangScheduling` from `plugins.permit.enabled`, silent field drop of `schedulingConstraints` when disabled, and `workloadbuilder` ([Kubernetes v1.38 WAS Blog](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/), [TAS Scheduling-Eviction Docs](https://kubernetes.io/docs/concepts/scheduling-eviction/topology-aware-scheduling/)).
- **Project / Design Claims**:
  - Upstream reports adaptive placement sampling preserves predictable large-cluster scheduling latency in `v1.38` Beta; validate `scheduler_placement_evaluation_duration_seconds` on `Fleet` staging workloads before tuning `percentageOfPlacementsToScore`.
- **Speculation**:
  - The exact release (`v1.39` vs. `v1.40`) in which `TopologyAwareWorkloadScheduling` and `CompositePodGroup` flip to enabled-by-default or GA is not yet finalized; keep feature gates explicitly declared in Talos/Omni cluster templates.

## Primary Citations

- [Kubernetes Blog — Kubernetes v1.38: Workload-Aware Scheduling Core Is Now Beta (Dec 17, 2026)](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/)
- [GitHub — KEP-5732: Topology-Aware Workload Scheduling](https://github.com/kubernetes/enhancements/blob/master/keps/sig-scheduling/5732-topology-aware-workload-scheduling/README.md)
- [Kubernetes Enhancements — KEP-5732](https://www.kubernetes.dev/resources/keps/5732/)
- [Kubernetes Docs — Topology-Aware Workload Scheduling (Workload API)](https://kubernetes.io/docs/concepts/workloads/workload-api/topology-aware-scheduling/)
- [Kubernetes Docs — Topology-Aware Workload Scheduling (`KubeSchedulerConfiguration`)](https://kubernetes.io/docs/concepts/scheduling-eviction/topology-aware-scheduling/)
