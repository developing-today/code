# Kube-OVN CNI: Kubernetes VPC Multi-Tenancy, Static IPs & KubeVirt Networking

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

**Kube-OVN** brings Open Virtual Network (OVN/OVS) software-defined networking into Kubernetes—providing tenant VPCs, static pod/VM IP assignment, BGP/underlay VLAN attachment, and KubeVirt live-migration IP preservation. With [Cozystack 1.8](../software-tools/cozystack-kubernetes-paas-talos-linstor-kubeovn.md) introducing its eBPF-based `cozyplane` alternative to replace Kube-OVN + Cilium + `kube-proxy`, evaluating Kube-OVN's operational complexity vs. pure-eBPF VPC CNIs is directly actionable for bare-metal Talos clusters.

## Research Questions for `r2` Promotion

1. **OVS Kernel Module vs. eBPF (`cozyplane` / Cilium)**: Compare dataplane throughput, CPU overhead, and operational failure modes (`ovs-vswitchd` / OVN northbound/southbound DB recovery) on immutable Talos Linux.
2. **KubeVirt Live Migration & Underlay VLANs**: Verify zero-drop ARP/GARP convergence during VM live migration across Kube-OVN vs. `cozyplane`.
3. **BGP / External Load Balancing**: Document Kube-OVN + MetalLB/FRR integration for bare-metal homelab and colocation racks.

## Related Catalog Entries

- [Cozystack 1.8: Kubernetes PaaS on Talos, LINSTOR & `cozyplane`](../software-tools/cozystack-kubernetes-paas-talos-linstor-kubeovn.md)
- [XCP-ng, Xen Orchestra & XOSTOR](../software-tools/xcpng-xen-orchestra-xostor-linstor-drbd.md)

## Initial Sources

- [Cozystack 1.8 Release Blog — `cozyplane` vs. Kube-OVN (Dec 15, 2026)](https://cozystack.io/blog/2026/12/cozystack-1-8-etcd-cozyplane-vpc-credentials-observability/)
