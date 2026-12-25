# Starter Draft: Kubernetes 1.37 `PodGroup` DRA Claims & Kueue for `fleet` GPU Workloads

- **Slug**: `k8s-137-podgroup-dra-claims-and-kueue-for-fleet-gpu-starter`
- **Category**: Kubernetes GPU Scheduling & Multi-Tenant Queuing
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Kubernetes v1.37 Workload / `PodGroup` (`v1beta1`), DRA Workload `ResourceClaims` (KEP-5729) & Kueue Gang Scheduling (2026)](./kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026.md)
  - [Kubernetes 1.36 DRA Partitionable GPUs & Device Taints on Talos Starter](./kubernetes-136-dra-partitionable-gpus-and-device-taints-on-talos-starter.md)
- **Tracking**: `Refs #20785`

## Seed Notes & Actionable Checklist

1. **Migrate Alpha Schemas**: Update any `scheduling.k8s.io/v1alpha2` manifests to `v1beta1` and rename `disruptionMode` from `PodGroup`/`Pod` to `all`/`single` before upgrading to Kubernetes `v1.37`.
2. **Split Claim Patterns**: Use `PodGroup`-level `ResourceClaimTemplate` (KEP-5729) for shared multi-pod fabric/partition claims, and keep per-Pod `ResourceClaimTemplate` for independent per-replica GPU-NIC pairs.
3. **Keep Kueue as Admission Front-Door**: Retain Kueue for multi-tenant fair-share quotas and ClusterQueue borrowing; delegate atomic gang placement and `disruptionMode: {all: {}}` preemption protection to `kube-scheduler`.
