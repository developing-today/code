# KubeVirt (`v1.5`–`v1.10.0`, 2025–2026): Multi-Hypervisor HAL, Intel TDX, CBT Backups, C-Rewritten Monitor, and Talos + LINSTOR Live Migration

- **Tier**: `r2` (Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4, Batch 050)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Related Starter (`r1`)**: [KubeVirt VM Live Migration with LINSTOR/DRBD and Kube-OVN on Talos](./starter-kubevirt-vm-live-migration-with-linstor-drbd-and-kube-ovn-on-talos-2026.md)
- **Related Catalog Entries**:
  - [Incus 7.8 and IncusOS Immutable Hypervisor](./incus-78-and-incusos-2025-2026-immutable-hypervisor-linstor-driver-ovn-acls-and-routed-networks-2026.md)
  - [IncusOS with LINSTOR vs. Talos Linux and XCP-ng for Threadripper Homelab](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)
  - [OpenEBS Mayastor SPDK NVMe-oF on Talos Linux vs. LINSTOR/DRBD](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md)

## Executive Summary

Between `v1.5.0` (March 2025) and **`v1.10.0`** (November 18, 2026), KubeVirt evolved from a KVM-only pod wrapper into a hardened, low-overhead virtualization control plane targeting VMware repatriation and unified container+VM clusters on immutable OS substrates like Talos Linux ([KubeVirt User Guide Release Notes](https://kubevirt.io/user-guide/release_notes/); [Talos Linux Security Case](https://stribog.com/blog/talos-linux-immutable-kubernetes-os-security-case)). The defining 2026 milestones are **`v1.8.0`** (multi-hypervisor HAL, Intel TDX attestation, PCIe NUMA topology awareness, `passt` networking promotion, Changed Block Tracking incremental backups, and replicated block live migration without NFS shims) and **`v1.10.0`** (Kubernetes `v1.37` alignment, a C-rewritten `virt-launcher-monitor` shrinking per-VM monitor memory to ~2 MiB, Alpha ARM64 UEFI Secure Boot, and hardened CBT overlay naming) ([This Month in KubeVirt: March 2026](https://portworx.com/blog/this-month-in-kubevirt-march-2026/); [KubeVirt User Guide Release Notes](https://kubevirt.io/user-guide/release_notes/)).

## Release Trajectory (`v1.5.0`–`v1.10.0`)

| Version       | Release Date | K8s Alignment | Key Capabilities                                                                                                                                                                                                       |
| :------------ | :----------- | :------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v1.5.0`**  | `2025-03-13` | `1.32`        | Baseline 2025 LTS-era VM orchestration                                                                                                                                                                                 |
| **`v1.7.0`**  | `2025-11-27` | `1.34`        | Follow-on to Nov 2025 Security Audit & EVPN cross-cluster live migration blog work                                                                                                                                     |
| **`v1.8.0`**  | `2026-03-24` | `1.35`        | Multi-hypervisor HAL, Intel TDX confidential computing, PCIe NUMA awareness, live NAD updates, `passt` promotion, CBT incremental backups, `ContainerPath` volumes, Mayastor NVMe-oF replicated block live migration   |
| **`v1.10.0`** | `2026-11-18` | `1.37` (N-2)  | C-rewritten `virt-launcher-monitor` (~2 MiB, `#19240`), Alpha ARM64 UEFI Secure Boot (`#17135`), CBT overlays keyed by volume+PVC (`#19688`), `ContainerPath` Beta (`#19382`), `MDevVGPULiveMigration` gate (`#19546`) |

_Sources: [KubeVirt User Guide Release Notes](https://kubevirt.io/user-guide/release_notes/), [KubeVirt Blogs by Date](https://kubevirt.io/blogs/date.html), [This Month in KubeVirt: March 2026 — Portworx](https://portworx.com/blog/this-month-in-kubevirt-march-2026/)._

## Core 2026 Architectural Shifts

1. **Per-VM Control Plane Overhead (`v1.10.0`)**: Rewriting `virt-launcher-monitor` in C (`#19240`) drops the per-VM monitor resident footprint to roughly **2 MiB** — meaningful on dense bare-metal nodes running dozens of small utility/appliance VMs alongside containers.
2. **Multi-Hypervisor HAL & Confidential VMs (`v1.8.0`–`v1.10.0`)**: Abstracting the hypervisor layer opens the door beyond QEMU/KVM, while Intel TDX attestation (`v1.8.0`) and Alpha ARM64 UEFI Secure Boot (`v1.10.0`, `#17135`) extend hardware-rooted VM trust across both x86-64 and ARM64 fleets.
3. **Storage & Backup Maturation (CBT + Replicated Block)**:
   - **Changed Block Tracking (CBT)** landed in `v1.8.0` for incremental VM backups and was hardened in `v1.10.0` (`#19688`) by keying overlay files on volume + PVC name to avoid collisions.
   - **Replicated Block Live Migration**: Both **LINSTOR/DRBD** (RWX block volumes via LINSTOR CSI `1.11.3+` / Operator `2.11.0`, with `nri-volume-qos` IOPS/bandwidth limits and `maxConcurrentEvacuations` for safe node drains) and **OpenEBS Mayastor NVMe-oF** (`v1.8.0` milestone) now support direct block-mode live migration without an NFS shim ([LINBIT KubeCon NA 2026 Roundup](https://linbit.com/blog/meet-linbit-at-kubecon-north-america-2026-a-linstor-in-kubernetes-development-roundup/); [Using LINSTOR with KubeVirt](https://linbit.com/blog/using-linstor-in-kubernetes-to-create-manage-persistent-storage-for-kubevirt-vms/)).
4. **Networking Trap for Live Migration (`Kube-OVN` vs. Bridge Mode)**:
   - Standard pod bridge networking breaks seamless KubeVirt live migration when a VM's IP changes across nodes.
   - Pairing KubeVirt with **Kube-OVN** preserves the VM's IP across live migrations out of the box — the exact reference stack (**Talos + KubeVirt + LINSTOR + Kube-OVN**) validated by both LINBIT's KubeVirt walkthrough and CNCF Sandbox project Cozystack ([Using LINSTOR with KubeVirt](https://linbit.com/blog/using-linstor-in-kubernetes-to-create-manage-persistent-storage-for-kubevirt-vms/); [Cozystack Stack Overview](https://edgecontinuum.com/cozystack-alternative/)).
   - For unprivileged pod-network VMs, `v1.8.0` promoted **`passt`** user-space networking, eliminating `CAP_NET_ADMIN` requirements for common egress/ingress topologies.

## Comparison: KubeVirt on Talos vs. IncusOS vs. XCP-ng

| Dimension                      | KubeVirt `v1.10` on Talos `v1.13+`                                  | IncusOS (`Incus 7.8+`)                                   | XCP-ng (`8.3+` / Xen)                             |
| :----------------------------- | :------------------------------------------------------------------ | :------------------------------------------------------- | :------------------------------------------------ |
| **Control Plane**              | Kubernetes CRDs (`VirtualMachine`, `DataVolume`), GitOps-native     | Immutable Linux appliance + `incus` API / OVN            | XenAPI (`xapi`) + Xen Orchestra                   |
| **Container + VM Unification** | Native: VMs and Pods share K8s scheduling, RBAC, NetworkPolicy, CSI | Strong: OCI app containers + system containers + KVM VMs | VM-centric (containers live inside guest VMs)     |
| **Block Storage HA**           | LINSTOR/DRBD (`2.11+` QoS + consistency groups) or Mayastor NVMe-oF | Native LINSTOR driver or ZFS/Ceph                        | XOSTOR (LINSTOR/DRBD), NFS, iSCSI                 |
| **Live Migration Networking**  | Requires Kube-OVN / Multus L2 or EVPN to preserve VM IP             | Native OVN logical switches                              | Native Xen bridge/VLAN + SDN                      |
| **Operational Complexity**     | Higher (K8s + CNI + CDI + CSI upgrades every ~4 months)             | Low-to-moderate (single immutable OS + Incus)            | Low-to-moderate (dedicated hypervisor team model) |

_Cross-reference: See [IncusOS with LINSTOR vs. Talos Linux and XCP-ng](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md) and [OpenEBS Mayastor vs. LINSTOR/DRBD on Talos](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md) for storage benchmarks and Threadripper homelab tradeoffs._

## Practical Guidance for `fleet` / Homelab Clusters

- **Choose KubeVirt on Talos** when Kubernetes is already the primary control plane and you want a single GitOps pipeline, unified LINSTOR/DRBD storage (`nri-volume-qos` to isolate noisy-neighbor VMs), and an immutable minimal-CVE node OS ([Talos Linux Security Case](https://stribog.com/blog/talos-linux-immutable-kubernetes-os-security-case)).
- **Choose IncusOS or XCP-ng** when VMs are the primary abstraction and you want to avoid tying hypervisor maintenance to Kubernetes N-2 upgrade windows.
- **Verify CNI before enabling live migration**: Validate Kube-OVN (or Multus L2 bridge) IP persistence in staging before relying on node-drain live migrations.

## Primary Sources

- [KubeVirt User Guide Release Notes](https://kubevirt.io/user-guide/release_notes/)
- [KubeVirt Blogs by Date](https://kubevirt.io/blogs/date.html)
- [This Month in KubeVirt: March 2026 — Portworx](https://portworx.com/blog/this-month-in-kubevirt-march-2026/)
- [Meet LINBIT at KubeCon North America 2026 & LINSTOR in Kubernetes Roundup (Sep 4, 2026)](https://linbit.com/blog/meet-linbit-at-kubecon-north-america-2026-a-linstor-in-kubernetes-development-roundup/)
- [Using LINSTOR in Kubernetes to Create & Manage Persistent Storage for KubeVirt VMs (May 30, 2025)](https://linbit.com/blog/using-linstor-in-kubernetes-to-create-manage-persistent-storage-for-kubevirt-vms/)
- [Talos Linux: The Security Case for an Immutable OS (Jun/Dec 2026)](https://stribog.com/blog/talos-linux-immutable-kubernetes-os-security-case)
- [Cozystack Stack Overview (Nov 2, 2026)](https://edgecontinuum.com/cozystack-alternative/)
