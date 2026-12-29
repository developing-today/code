# Kubernetes KEP-5732: Topology-Aware Workload Scheduling

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track F (`F811-F813`)
- Batch: `21513-b614` (`offset-producer-seat`)

## Overview

Kubernetes KEP-5732 (_Topology-aware workload scheduling_) extends `kube-scheduler` and the Kubernetes Workload API (`scheduling.k8s.io/v1beta1`, graduated to Beta in Kubernetes v1.38 alongside `CompositePodGroup`) to co-locate pods belonging to a `PodGroup` within a shared topological domain (such as a rack, switch fabric, or NVLink island) defined by a node label. It integrates directly with the scheduler's pod-level filtering, scoring, and Workload-Aware Preemption (WAP) pipelines without requiring external scheduler controllers.

## Three-Phase Scheduling Algorithm

1. **Phase 1 -- Candidate Placement Generation**:
   - Introduces the `PlacementGeneratePlugin` Scheduling Framework interface, implemented by the new `TopologyPlacementGenerator` plugin.
   - Partitions cluster nodes by distinct values of the designated topology node label (`TopologyConstraints`) to generate candidate `Placement` objects.
2. **Phase 2 -- Pod-Level Filtering and Feasibility Check**:
   - For each candidate `Placement`, runs the default workload scheduling algorithm over that placement's node subset using existing pod-level filter plugins.
   - Marks a `Placement` **Feasible** if all required pods fit (at least `minCount` pods for `gang` scheduling policy, or at least one pod for `basic` policy).
   - To bound latency in large clusters, feasible-placement evaluation stops once a cluster-size-interpolated percentage of generated placements has been evaluated: linearly decreasing from `100%` for small clusters to `10%` at `5,000` nodes, with a hard lower bound of `5%` (while always attempting to find at least one feasible placement).
3. **Phase 3 -- Placement Scoring and Selection**:
   - Introduces the `PlacementScorePlugin` interface, implemented by `NodeResourcesFit` to score feasible placements for tightest fit (maximizing utilization and minimizing fragmentation).
   - Selects the highest-scoring feasible placement and proceeds with pod-by-pod binding, prebinding each pod to its assigned node via `nominatedNodeName`.

## Hierarchical & Preemption Integration

- **Multi-Level Top-Down Resolution**: Paired with the `CompositePodGroup` API (`scheduling.k8s.io/v1beta1`), `kube-scheduler` resolves nested topology constraints top-down, confining child group candidate domains within the topology domain selected for the parent group.
- **Workload-Aware Preemption (WAP)**: WAP invokes the pod group scheduling algorithm as a callback. When the `TopologyAwareWorkloadScheduling` gate is enabled, that callback runs the placement algorithm after tentative victim removal, selects the best feasible placement, and reprieves as many victims as possible.
- **Feature Gates & API Activation**: Requires enabling `scheduling.k8s.io/v1beta1` (`--runtime-config=scheduling.k8s.io/v1beta1=true`) plus both `GenericWorkload` and `TopologyAwareWorkloadScheduling` feature gates on each participating control-plane component.
- **Complexity & Upgrade Safety**: Single-workload scheduling complexity remains $O(\text{\#pods} \times \text{\#nodes})$, tracked by the `scheduler_perf` `TopologyAwareScheduling` benchmark. Because the placement engine is purely in-memory inside the leader `kube-scheduler`, upgrades and downgrades fall back safely without version-skew hazards.

## Primary Sources

- KEP-5732: Topology-aware workload scheduling: https://www.kubernetes.dev/resources/keps/5732/
- Kubernetes v1.38 Blog -- Workload-Aware Scheduling Core Is Now Beta: https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/
- Kubernetes v1.37 Blog -- Advancing Workload-Aware Scheduling: https://kubernetes.io/blog/2026/09/08/kubernetes-v1-37-advancing-workload-aware-scheduling/
  Kubernetes KEP-5732 (_Topology-aware workload scheduling_) extends `kube-scheduler` and the Kubernetes Workload API (`scheduling.k8s.io/v1beta1`, graduated to Beta in Kubernetes v1.38 alongside `CompositePodGroup`) to co-locate pods belonging to a `PodGroup` within a shared topological domain (such as a rack, switch fabric, or NVLink island) defined by a node label. It integrates directly with the scheduler's pod-level filtering, scoring, and Workload-Aware Preemption (WAP) pipelines without requiring external scheduler controllers.
