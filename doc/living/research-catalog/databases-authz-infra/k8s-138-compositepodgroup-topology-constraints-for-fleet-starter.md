# Starter: Kubernetes `v1.38` `CompositePodGroup` & Topology Constraints for `Fleet`

- **Slug**: `k8s-138-compositepodgroup-topology-constraints-for-fleet-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b063`
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Kubernetes `v1.38` KEP-5732 Topology-Aware Workload Scheduling & `CompositePodGroup` (2026)](./kubernetes-kep-5732-topology-aware-workload-scheduling-and-compositepodgroup-2026.md)
  - [Kubernetes `v1.37` DRA `PodGroup` Workload Claims & Kueue Gang Scheduling (2026)](./kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026.md)

## Goal

Adopt Kubernetes `v1.38` `CompositePodGroup` and KEP-5732 topology constraints in `Fleet` GPU/distributed clusters alongside Kueue admission.

## Proposed Checks

1. **Feature Gates & Node Labels**: Enable `TopologyAwareWorkloadScheduling` + `CompositePodGroup` on staging `v1.38` clusters and enforce non-empty zone/rack/NUMA node labels on all Talos workers (unlabeled nodes are silently excluded).
2. **`workloadbuilder` Operator Integration**: Use upstream `workloadbuilder` (`GenerateWorkloadName`, `ValidationInput.OldRoot`) in `Fleet` workload controllers so hierarchy errors fail at admission time.
3. **Immutable Constraint Rollouts**: Handle `schedulingConstraints` immutability via `PodGroup` recreation on Job suspend/resume.
