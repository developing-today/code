# Clastix Kamaji: Hosted Kubernetes Control Planes on Bare Metal & Talos

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

**Clastix Kamaji** runs tenant Kubernetes control planes (`kube-apiserver`, `kube-controller-manager`, `kube-scheduler`) as standard Pods inside a management cluster rather than dedicating 3 VMs or bare-metal nodes per cluster ([Kamaji / Talos Hosted Control Planes discussion](https://www.reddit.com/r/kubernetes/comments/1oqydwe/making_hosted_control_planes_possible_with_talos/)). Combined with [Cozystack 1.8](../software-tools/cozystack-kubernetes-paas-talos-linstor-kubeovn.md)'s dedicated per-cluster `EtcdCluster` + Kamaji `DataStore` model, Kamaji dramatically cuts multi-cluster overhead for self-hosted platforms.

## Research Questions for `r2` Promotion

1. **Talos Worker Integration**: Document how Cozystack and the Talos Hosted Control Planes working group bootstrap Talos worker nodes against pod-hosted Kamaji control planes without `kubeadm`.
2. **Datastore Backends**: Compare dedicated per-tenant `etcd` vs. shared multi-tenant `etcd` vs. SQL (`kine`/PostgreSQL) backing Kamaji `DataStore` resources.
3. **CA Rotation & Disaster Recovery**: Verify Cozystack 1.8's separate `etcd` + volume backup/restore workflow and expiring-CA warnings.

## Related Catalog Entries

- [Cozystack 1.8: Kubernetes PaaS on Talos, LINSTOR & `cozyplane`](../software-tools/cozystack-kubernetes-paas-talos-linstor-kubeovn.md)

## Initial Sources

- [Cozystack 1.8 Release Blog — Dedicated etcd & Kamaji DataStore (Dec 15, 2026)](https://cozystack.io/blog/2026/12/cozystack-1-8-etcd-cozyplane-vpc-credentials-observability/)
- [Making Hosted Control Planes possible with Talos (Nov 2025)](https://www.reddit.com/r/kubernetes/comments/1oqydwe/making_hosted_control_planes_possible_with_talos/)
