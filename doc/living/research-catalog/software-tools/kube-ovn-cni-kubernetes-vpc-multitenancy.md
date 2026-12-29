# Kube-OVN CNI: Kubernetes VPC Multi-Tenancy, Static IPs & KubeVirt Networking

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b015-v1`)
- **Last Verified**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Tracking**: `Refs #20785`

## 1. Executive Summary

**Kube-OVN** is a CNCF Kubernetes CNI fabric built on **Open Virtual Network (OVN)** and **Open vSwitch (OVS)** that brings IaaS-grade software-defined networking—isolated tenant **VPCs**, deterministic **static Pod/VM IP and MAC allocation**, **underlay VLAN** attachment, **BGP/EVPN** egress, and **KubeVirt VM live-migration** IP preservation—into Kubernetes clusters ([Kube-OVN Architecture](https://kubeovn.github.io/docs/v1.17.x/en/reference/architecture/), [Kube-OVN `NEXT.md`](https://github.com/kubeovn/kube-ovn/blob/master/NEXT.md)).

While Kube-OVN remains one of the most feature-complete VPC CNIs for hybrid container + KubeVirt bare-metal clouds, [Cozystack 1.8](../software-tools/cozystack-kubernetes-paas-talos-linstor-kubeovn.md) (Dec 15, 2026) notably introduced **`cozyplane`**—an eBPF-based CNI with an aggregated API server (`sdn.cozystack.io`) that replaces Kube-OVN, Cilium, and `kube-proxy` simultaneously ([Cozystack 1.8 Release Blog](https://cozystack.io/blog/2026/12/cozystack-1-8-etcd-cozyplane-vpc-credentials-observability/)). Evaluating Kube-OVN's OVN/OVS control-plane depth against pure-eBPF VPC alternatives is directly actionable for immutable bare-metal Talos clusters and `Fleet` infrastructure.

## 2. Architecture & Component Mechanics

Kube-OVN splits its architecture into three cleanly separated planes ([Kube-OVN Architecture](https://kubeovn.github.io/docs/v1.17.x/en/reference/architecture/)):

| Plane / Component                                                                                   | Deployment Model                         | Responsibilities                                                                                                                                                                                                                                     |
| :-------------------------------------------------------------------------------------------------- | :--------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`ovn-central`** (`ovn-nb`, `ovn-sb`, `ovn-northd`)                                                | Stateful/HA Control Plane Deployment     | `ovn-nb` stores logical VPC/switch/router/ACL intent; `ovn-northd` compiles northbound intent into logical flows in `ovn-sb`; `ovn-sb` tracks logical flows + physical node chassis bindings (Raft-replicated OVSDB)                                 |
| **`ovs-ovn`** (`openvswitch`, `ovsdb`, `ovn-controller`)                                            | Node `DaemonSet`                         | Runs on every worker; `ovn-controller` translates `ovn-sb` logical flows into local OpenFlow rules programmed into `ovs-vswitchd`                                                                                                                    |
| **`kube-ovn-controller`**                                                                           | Control Plane Deployment                 | Bridges Kubernetes API objects (`Pod`, `Subnet`, `Vpc`, `IP`, `Vip`, `NetworkPolicy`) to `ovn-nb`; allocates Pod/VM IPs and writes CIDR/gateway/route metadata to Pod annotations                                                                    |
| **`kube-ovn-cni`**                                                                                  | Node `DaemonSet` + `/opt/cni/bin` binary | Reads Pod annotations on CNI `ADD`/`DEL`, creates/binds `veth` pairs to OVS ports, configures `ovn0` host bridge, VLAN/Underlay/EIP interfaces, QoS, and host `iptables`/`ipset`/routes                                                              |
| **Ops & Edge Extensions** (`kube-ovn-speaker`, `kube-ovn-pinger`, `kube-ovn-monitor`, `kubectl-ko`) | `DaemonSet`s + Go CLI                    | `kube-ovn-speaker` advertises Pod/Subnet routes over BGP; `kube-ovn-pinger` monitors node OVS health/latency; `kubectl-ko` (rewritten in Go post-v1.16) provides workload exec, VM packet capture across live migration, and native flow diagnostics |

## 3. Capabilities & v1.15–v1.16+ Feature Evolution

Recent upstream releases (`v1.15.x`, `v1.16.0`, and post-`v1.16.0` targeting OVN `26.03` / OVS `3.7`) directly addressed Kube-OVN's historical pain points ([Kube-OVN `NEXT.md`](https://github.com/kubeovn/kube-ovn/blob/master/NEXT.md)):

- **KubeVirt Live Migration & Multi-NIC**:
  - Multi-chassis live-migration options now apply to **all VM NICs**, not just the primary interface (`#6241`), preserving IP/MAC identity across chassis handoff.
  - Static IP/MAC allocation is supported across multiple interfaces on the same logical switch (`#6060`), alongside `kubectl-ko` VM/VMI packet capture across live migration (`#7621`).
  - Underlay VLAN attachment (`ProviderNetwork` + `Vlan` + `Subnet`) bridges dedicated physical NICs directly to storage/tenant VLANs with zero Geneve/VXLAN encapsulation overhead; note that when paired with **Multus**, each Multus `NetworkAttachmentDefinition` is single-IP-family (IPv4 or IPv6, not dual-stack) and requires a dedicated physical NIC per underlay bridge ([Alauda Multus + Kube-OVN Guide](https://docs.alauda.io/container_platform/4.4/storage/storagesystem_ceph/how_to/configure-multus-multi-nic)).
- **BGP, EVPN & MetalLB Integration**:
  - **VPC Egress Gateway** supports **BGP and EVPN (L3VPN)** by running **FRR** inside the egress gateway Pod (`#6224`), and **VPC NAT Gateway** can back `LoadBalancer` Services via shared `nftables` DNAT (`#7047`, `#7403`) with automatic Gratuitous ARP (GARP) on initialization (`#5607`) to accelerate L2 convergence.
  - **MetalLB** underlay integration supports IPv6 and dual-stack (`#6159`), and BGP speaker parameters can be loaded from YAML (`#6933`).
- **Operational Reliability & Non-Primary Mode**:
  - Automatic **OpenFlow synchronization** detects and recovers stale or missing OVS flows (`#6117`).
  - **OVN DB Raft hardening** backs up the Raft header before cluster rejoin to improve recovery (`#6106`).
  - **Non-primary CNI mode** (`#5618`) lets Kube-OVN run purely as a secondary network (e.g., for KubeVirt VMs or storage VLANs) alongside a lightweight eBPF primary CNI without allocating unused primary logical switch ports.

## 4. Trade-Offs: Kube-OVN vs. `cozyplane` vs. Cilium vs. Calico

| Dimension                        | Kube-OVN (OVN/OVS)                                                                                                            | Cozystack 1.8 `cozyplane` (eBPF)                                                        | Cilium (eBPF)                                                                        | Calico (BGP / eBPF)                               |
| :------------------------------- | :---------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------- | :------------------------------------------------ |
| **Dataplane**                    | OVS kernel module (`openvswitch`) or DPDK + OpenFlow                                                                          | Pure eBPF + socket-level `kube-proxy` replacement (`sdn.cozystack.io`)                  | Pure eBPF (XDP/TC/socket LB)                                                         | `iptables` or eBPF                                |
| **Native Multi-Tenant VPCs**     | First-class (`Vpc`, `Subnet`, VPC NAT/Egress GW, overlapping CIDRs)                                                           | First-class tenant VPCs for K8s + KubeVirt                                              | No native overlapping-CIDR tenant VPC abstraction                                    | No native overlapping-CIDR tenant VPC abstraction |
| **KubeVirt Live Migration**      | Mature multi-chassis OVN port binding across all NICs (`#6241`)                                                               | Built for Cozystack KubeVirt VMs (newer, v1.8 Dec 2026)                                 | Requires Multus/bridge or external L2 plugin for VM static IP preservation           | Requires extra config/Multus for L2 VM migration  |
| **Talos Linux Immutability Fit** | Requires `openvswitch` kernel module + OVN Raft DB ops (`ovn-nb`/`ovn-sb`)                                                    | Purpose-built for Talos Linux; eliminates OVS + Cilium + `kube-proxy`                   | Native kernel eBPF; zero OVS dependency                                              | Native kernel routing/eBPF                        |
| **Primary Failure Modes**        | `ovn-nb`/`ovn-sb` OVSDB Raft split-brain or compaction stalls; stale OpenFlow rules; higher per-packet latency than pure eBPF | Early-stage maturity (introduced Dec 2026); tighter coupling to Cozystack control plane | eBPF verifier/kernel-version sensitivity; lacks built-in OpenStack-style VPC NAT/EIP | Complex BGP mesh tuning at scale                  |

## 5. Epistemic Verification Notes

- **Verified Facts**:
  - Kube-OVN's component architecture (`ovn-central`, `ovs-ovn`, `kube-ovn-controller`, `kube-ovn-cni`, `kube-ovn-speaker`, `kube-ovn-pinger`) is verified directly from [Kube-OVN Architecture Docs](https://kubeovn.github.io/docs/v1.17.x/en/reference/architecture/).
  - Specific `v1.15`–post-`v1.16` features (`#6241` KubeVirt multi-NIC live migration, `#6224` FRR BGP/EVPN egress gateway, `#6159` MetalLB dual-stack underlay, `#6117` OpenFlow auto-recovery, `#6106` Raft header backup, `#7357` OVN 26.03 / OVS 3.7, `#7606`/`#7621` Go `kubectl-ko` live-migration capture) are verified from [kubeovn/kube-ovn `NEXT.md`](https://github.com/kubeovn/kube-ovn/blob/master/NEXT.md).
  - Cozystack 1.8's `cozyplane` eBPF CNI replacing Kube-OVN + Cilium + `kube-proxy` is verified from [Cozystack 1.8 Release Blog](https://cozystack.io/blog/2026/12/cozystack-1-8-etcd-cozyplane-vpc-credentials-observability/).
- **Vendor / Community Claims**:
  - General CNI latency/scalability comparisons (e.g., eBPF `<1 ms` vs. higher OVS latency in some workloads, and Kube-OVN suitability for >1,000-node OpenStack-integrated hybrid clouds) come from secondary ecosystem comparisons ([Comparing Kubernetes Networking Solutions](https://medium.com/@EugenyDeec/comparing-kubernetes-networking-solutions-from-basic-connectivity-to-advanced-security-a6b930f5881d)) rather than controlled bare-metal Talos benchmarks.
- **Speculation / Open Verification**:
  - Direct packet-loss / ARP-convergence millisecond benchmarks comparing Kube-OVN `v1.16` (`#6241` multi-chassis) vs. Cozystack 1.8 `cozyplane` during live KubeVirt migration on identical Talos bare-metal nodes have not yet been published and require lab measurement.

## 6. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`Fleet` & Bare-Metal Homelab (Talos + KubeVirt)**: For clusters running **only containers**, Cilium or `cozyplane` avoids OVN's `ovn-nb`/`ovn-sb` Raft operational surface. For clusters requiring **overlapping-CIDR tenant VPCs, static VM/Pod IPs, BGP/EVPN egress, and multi-NIC KubeVirt live migration** today, Kube-OVN (either primary or in **non-primary CNI mode `#5618`** alongside Cilium) remains the battle-tested choice until `cozyplane` matures across multiple releases.
- **`Launchpad` & `Super`**: Declarative `Subnet`/`Vpc`/`IPPool` CRDs map cleanly to multi-tenant preview environments and isolated build/deploy sandboxes without manual switch reconfiguration.
- **`id` & Roc Services**: Deterministic static Pod/VM IPs (`IP` / `Vip` CRDs) simplify peer-discovery bootstrapping and WireGuard/Iroh relay pinning for `id` sync nodes in private bare-metal racks, while keeping application-level auth independent of L3 network identity.

## 7. Related Catalog Entries & Primary Sources

- [Cozystack 1.8: Kubernetes PaaS on Talos, LINSTOR & `cozyplane`](../software-tools/cozystack-kubernetes-paas-talos-linstor-kubeovn.md)
- [XCP-ng, Xen Orchestra & XOSTOR](../software-tools/xcpng-xen-orchestra-xostor-linstor-drbd.md)
- [Kamaji Hosted Kubernetes Control Planes](../software-tools/kamaji-hosted-kubernetes-control-planes.md)
- [Kube-OVN Official Documentation — Architecture (`v1.17.x`)](https://kubeovn.github.io/docs/v1.17.x/en/reference/architecture/)
- [GitHub — `kubeovn/kube-ovn` `NEXT.md` (v1.15–post-v1.16 Changelog)](https://github.com/kubeovn/kube-ovn/blob/master/NEXT.md)
- [Kube-OVN Documentation — What's Next / Release Notes](https://kube-ovn.readthedocs.io/zh-cn/stable/reference/next/)
- [Cozystack 1.8 Release Blog — `cozyplane` vs. Kube-OVN (Dec 15, 2026)](https://cozystack.io/blog/2026/12/cozystack-1-8-etcd-cozyplane-vpc-credentials-observability/)
- [Alauda Container Platform — Configuring Multus Multi-NIC Underlay with Kube-OVN](https://docs.alauda.io/container_platform/4.4/storage/storagesystem_ceph/how_to/configure-multus-multi-nic)
