# Kube-OVN (v1.15+): OVN/OVS VPCs, KubeVirt Multi-NIC Live Migration, BGP/EVPN FRR Egress, OpenFlow Self-Healing & Cilium Trade-Offs on Talos and Cozystack (2025–2026)

- **Lane:** Research Library Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b254-v1`)
- **Last Verified:** 2027-01-02
- **Tracking:** Refs #20785
- **Relevance:** `fleet` bare-metal Kubernetes networking, Talos + KubeVirt + LINSTOR/DRBD virtualization, Cozystack evaluation, and CNI selection against Cilium

## Executive Summary

[Kube-OVN](https://www.kube-ovn.io/) is a CNCF Sandbox ([accepted January 26, 2021](https://www.cncf.io/projects/kube-ovn/)) Kubernetes CNI and software-defined networking (SDN) fabric that exposes Open Virtual Network (OVN) and Open vSwitch (OVS) primitives—multi-tenant VPCs with overlapping CIDRs, namespaced subnets, NAT gateways, Elastic IPs (EIPs), VLAN underlays, and OVN ACLs—as native Kubernetes CRDs. While eBPF-native CNIs such as Cilium remain leaner for pure container workloads, Kube-OVN has emerged as the de facto virtualization-grade CNI for **KubeVirt** clusters: at KubeVirt's [CNCF Graduation (November 10, 2026)](https://www.cncf.io/announcements/2026/11/10/cloud-native-computing-foundation-announces-kubevirt-graduation/), CNCF highlighted Swisscom's sovereign managed Kubernetes platform running KubeVirt + Kube-OVN across **390 clusters and 2,100 worker nodes**, alongside SUSE's KubeCon NA 2025 virtualization architecture, [Kubermatic Virtualization 1.1](https://www.kubermatic.com/blog/what-is-kubevirt-and-how-does-it-fit-into-kubermatic-virtualization/) (April 2026), and [Cozystack](https://github.com/cozystack/cozystack/blob/main/ROADMAP.md) (Talos + KubeVirt + LINSTOR + Kube-OVN).

Post-`v1.15.0` upstream development ([Kube-OVN Next Reference](https://kube-ovn.readthedocs.io/zh-cn/stable/reference/next/)) directly addresses the historical pain points of running OVN/OVS in production: multi-chassis live-migration options now cover **all** KubeVirt VM NICs (`#6241`), VPC Egress Gateways gain **BGP and EVPN (L3VPN)** via embedded **FRR** (`#6224`), automatic OpenFlow synchronization detects and repairs stale/missing OVS flows (`#6117`), OVN Raft databases back up headers before cluster rejoin (`#6106`), and `kube-ovn-controller` strips `managedFields` (`#6119`) and adds informer field selectors (`#6091`) to cut control-plane memory and API-server pressure.

## Core Architecture & Virtualization Capabilities

Kube-OVN maps Kubernetes networking onto OVN logical topologies rather than host-local IPAM + flat pod routing ([Kube-OVN Overview](https://www.kube-ovn.io/), [KubeVirt + Kube-OVN Guide](https://www.kube-ovn.io/news/kubevirt-kube-ovn-networking-for-cloud-native-virtualization)):

1. **Multi-Tenant VPCs & Overlapping CIDRs:** Each `Vpc` CRD maps to an OVN logical router with independent route tables, NAT gateways, EIPs, and isolated `Subnet` logical switches. Tenants can reuse overlapping RFC 1918 ranges without cluster-wide CIDR coordination.
2. **Underlay / VLAN & Dual-Stack Modes:** Subnets can run in Geneve overlay mode or directly attach to physical VLANs via OVS bridges (`ProviderNetwork` + `Vlan` CRDs), supporting IPv4, IPv6, and dual-stack addressing.
3. **KubeVirt Persistent VM Addressing:** Passing `--keep-vm-ip=true` or annotating VMIs with `ovn.kubernetes.io/ip_address` preserves a VM's IP and MAC across restarts and live migrations. Paired with Multus, operators separate tenant service NICs from dedicated live-migration and LINSTOR/DRBD replication networks, and can attach SR-IOV or OVS-DPDK interfaces for line-rate I/O.
4. **Multi-Cluster Interconnection & Telemetry:** Native OVN-IC connects logical switches across clusters at L3 without external mesh proxies; dynamic Pod/Gateway ingress and egress QoS, OVS traffic mirroring, and OVN ACL `NetworkPolicy` enforcement operate directly in the data path.
5. **Cilium Chaining Option:** Kube-OVN supports chaining/integrating with Cilium when teams need OVN subnet/VPC/VLAN IPAM alongside Cilium's eBPF service load balancing or observability.

## Post-`v1.15.0` Upstream Capabilities (2025–2026)

Per the [Kube-OVN upstream `next` release reference](https://kube-ovn.readthedocs.io/zh-cn/stable/reference/next/), recent milestones harden KubeVirt multi-NIC topologies, edge routing, RBAC/security, and OVN/OVS operational resilience:

| Area                        | Upstream Change                                                                                                                              | PR / Ref                           | Operational Impact                                                                                    |
| :-------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------- | :---------------------------------------------------------------------------------------------------- |
| **KubeVirt Live Migration** | Apply OVN multi-chassis options to **all** VM NICs, not only the primary interface                                                           | `#6241`                            | Eliminates secondary-NIC traffic blackholes during KubeVirt live migration on multi-homed VMs         |
| **Multi-Network Policy**    | Provider-scoped `NetworkPolicy` via `ovn.kubernetes.io/policy-for`                                                                           | `#6223`                            | Lets operators target Multus/secondary OVN attachments with standard Kubernetes `NetworkPolicy`       |
| **Static Multi-NIC IPAM**   | Static IP/MAC assignment for multiple interfaces on the same logical switch                                                                  | `#6060`                            | Unblocks virtual appliances, firewalls, and routers requiring dual legs on one subnet                 |
| **Per-Pod DHCP**            | Granular per-pod DHCP option annotations                                                                                                     | `#6475`                            | Customizes DNS, MTU, or PXE/boot options per VM without splitting subnets                             |
| **BGP & EVPN Egress**       | BGP and EVPN (L3VPN) support for VPC Egress Gateway using embedded **FRR**                                                                   | `#6224`                            | Integrates tenant VPC egress directly with top-of-rack Leaf/Spine fabrics without static route sprawl |
| **NAT & Underlay L3**       | MetalLB underlay IPv6/dual-stack (`#6159`), SNAT-EIP to FIP-EIP (`#6329`), shared native VLAN GW (`#6426`), FIP/SNAT/LB hairpin (`#6445`)    | `#6159`, `#6329`, `#6426`, `#6445` | Closes NAT hairpin and dual-stack underlay gaps for bare-metal multi-tenant gateways                  |
| **OVN-IC Transit**          | Vendor ID tagging on OVN-IC transit switches                                                                                                 | `#6186`                            | Cleanly partitions multi-cluster transit metadata                                                     |
| **Security & RBAC**         | Tiered `SecurityGroup` API (priority `1`–`16384`, `localAddress`, port matches); explicit RBAC verbs replacing `*`; ephemeral storage limits | `#6330`, `#6233`, `#6259`          | Hardens multi-tenant security rules and least-privilege cluster-role posture                          |
| **Self-Healing & OVN DB**   | Automatic OpenFlow sync to repair stale/missing OVS flows (`#6117`); OVN Raft header backup before rejoin (`#6106`)                          | `#6117`, `#6106`                   | Reduces manual `ovs-ofctl` intervention and protects OVN NB/SB Raft clusters during node recovery     |
| **Control-Plane Scale**     | Strip `managedFields` in informers (`#6119`), add field selectors (`#6091`), `BigInt` for `SubnetStatus` IP counts (`#6403`)                 | `#6119`, `#6091`, `#6403`          | Cuts `kube-ovn-controller` RAM/API load and prevents IPv6 `/64` counter overflows                     |

## CNI Trade-Offs: Kube-OVN vs. Cilium on Bare-Metal & Talos

Benchmarking literature—including the IETF BMWG CNI benchmarking draft ([`draft-samizadeh-bmwg-cni-benchmarking-02`](https://datatracker.ietf.org/doc/html/draft-samizadeh-bmwg-cni-benchmarking-02), April 22, 2026) and comparative CNI scalability studies ([ResearchGate CNI Assessment](https://www.researchgate.net/publication/347978527_Assessing_Container_Network_Interface_Plugins_Functionality_Performance_and_Scalability))—highlights a clear architectural split:

- **Data-Plane Mechanics & Overhead:** Cilium runs eBPF programs with Earliest Departure Time (EDT) pacing directly in the Linux kernel, yielding lower per-packet CPU overhead and faster service/kube-proxy replacement for dense microservice clusters. Kube-OVN relies on OVS kernel/DPDK datapaths and OVS QoS queues plus OVN NB/SB Raft databases, introducing higher control-plane footprint and OVS CPU overhead in exchange for full virtual-switch/router semantics.
- **When Kube-OVN Wins:** Clusters hosting **KubeVirt VMs** that need persistent IPs/MACs across live migrations, overlapping tenant VPCs, L2/VLAN underlay bridging, per-VM DHCP/EIPs, or BGP/EVPN L3VPN egress gateways.
- **When Cilium Wins:** Pure container/Kubernetes clusters prioritizing eBPF kube-proxy replacement, Gateway API L7 routing, Hubble flow observability, Tetragon runtime security, and minimal per-node memory/CPU overhead.
- **Cozystack & Talos Context:** [Cozystack](https://github.com/cozystack/cozystack/blob/main/ROADMAP.md) (updated August 25, 2026) standardizes on Talos Linux + KubeVirt + LINSTOR + Kube-OVN, with Q4 2026–Q1 2027 roadmap work promoting public IPs to a first-class resource alongside opt-in `blockstor`. On standalone Talos clusters, note that Kube-OVN requires OVS kernel modules (`openvswitch`) and careful `kube-ovn-cni` / OVN DB persistence configuration on immutable root filesystems.

## Recommendations for `developing-today/code` (`fleet`, `talos`, `homelab`)

1. **Keep Cilium as Default for Pure-Container `fleet` Clusters:** Retain Cilium + Cilium BGP Control Plane v2 for standard container workloads where eBPF efficiency, Gateway API, and Tetragon matter most.
2. **Adopt Kube-OVN (v1.15+) for KubeVirt + LINSTOR Virtualization Clusters:** Where `fleet` or `homelab` runs KubeVirt VMs requiring static IPs, multi-NIC live migration (`#6241`), or isolated tenant VPCs, pair Kube-OVN with LINSTOR/DRBD (either directly on Talos or via Cozystack).
3. **Enable Post-`v1.15.0` Resilience Features Day-1:** Turn on automatic OpenFlow flow synchronization (`#6117`), OVN Raft header backup (`#6106`), and explicit least-privilege RBAC (`#6233`); isolate DRBD replication and KubeVirt live migration onto a dedicated VLAN/Multus subnet so storage sync cannot starve OVN NB/SB Raft heartbeats.
4. **Evaluate BGP/EVPN Egress (`#6224`) vs. MetalLB/Cilium BGP:** On bare-metal clusters with FRR/BGP ToR switches, test Kube-OVN's FRR-backed VPC Egress Gateway for tenant-isolated egress before adding a separate MetalLB layer.

## Related Catalog Entries

- [Cilium 1.18–1.20 & Tetragon 1.8 (eBPF, Gateway API & Multi-Pool IPAM)](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
- [KubeVirt v1.5–v1.10 (Multi-Hypervisor HAL, TDX, CBT & Talos/LINSTOR Live Migration)](./kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md)
- [Cozystack 1.7–1.8 (`blockstor`, LINSTOR, Talm, Talos 1.14 & CNCF Incubation)](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)
- [Bare-Metal Kubernetes Load Balancing (Cilium BGP v2, MetalLB FRR-K8s, Kube-VIP & Talos Native VIP)](./bare-metal-kubernetes-load-balancing-2025-2026-cilium-bgp-v2-l2-announcements-metallb-frr-k8s-kube-vip-and-talos-native-vip-for-fleet-and-homelab-2026.md)
- [Incus 7.8 & IncusOS (Immutable Hypervisor, LINSTOR Driver, OVN ACLs & Routed Networks)](./incus-78-and-incusos-2025-2026-immutable-hypervisor-linstor-driver-ovn-acls-and-routed-networks-2026.md)
- [Starter: KubeVirt VM Live Migration with LINSTOR/DRBD and Kube-OVN on Talos](./starter-kubevirt-vm-live-migration-with-linstor-drbd-and-kube-ovn-on-talos-2026.md)
