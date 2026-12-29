# XCP-ng, Xen Orchestra & XOSTOR (LINSTOR/DRBD 9 Hyperconverged Storage)

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Overview

**XCP-ng** is an open-source Type-1 Xen hypervisor platform paired with **Xen Orchestra (XO)** for pool management, live migration, and incremental backups. Through a formal alliance between **Vates** and **LINBIT**, **XOSTOR** embeds **LINSTOR** and **DRBD** directly into XCP-ng pools as a `LinstorSR` SMAPI driver—turning each host's local disks into synchronously replicated, shared hyperconverged block storage without requiring an external SAN or NAS ([Vates VMS Docs: XOSTOR](https://docs.vates.tech/products/add-ons/xostor/), [Vates Storage Ecosystem](https://docs.vates.tech/compatible-solutions/storage-ecosystem/)).

## Verified Architecture, Limits & Operational Trade-Offs

### 1. XOSTOR Architecture & Provisioning Rules

- **Driver & Licensing**: XOSTOR is open-source (**GPLv3**, source in `xcp-ng/sm`) and managed via the Xen Orchestra Appliance web UI, with commercial Vates support available on Essential/Pro/Enterprise plans for pools of **3 or more hosts** ([Vates VMS Docs: XOSTOR](https://docs.vates.tech/products/add-ons/xostor/)).
- **Replication & Capacity Math**: Supports replication counts of **1, 2, or 3** copies per volume, configured at Storage Repository (SR) creation (**cannot be changed afterward**). Usable pool capacity equals the smallest host's disk capacity × number of hosts ÷ replication count ([Vates: XOSTOR Solution](https://vates.tech/van/vates/solutions/xostor-akt8xvdcaikvb73w6tuygfwq)).
- **Backends & HA Role**: Supports thick (`LVM`) or thin (`LVM_THIN`) provisioning and doubles as the **XCP-ng High Availability (HA) heartbeat storage** ([Vates VMS Docs: XOSTOR](https://docs.vates.tech/products/add-ons/xostor/)).

### 2. Critical Constraints & Hardware Sizing

- **2 TiB Virtual Disk Ceiling (No QCOW2 Yet)**: While **XCP-ng 8.3 LTS** made **QCOW2** generally available—raising the virtual disk limit from VHD's 2 TiB to **16 TiB** on other officially supported SRs (Local EXT, NFS, iSCSI, HBA)—**XOSTOR does not support QCOW2 yet**, leaving XOSTOR virtual disks capped at **2 TiB** until the SMAPIv3 port lands ([Vates VMS Docs: XOSTOR](https://docs.vates.tech/products/add-ons/xostor/), [Vates Storage Ecosystem](https://docs.vates.tech/compatible-solutions/storage-ecosystem/)).
- **Network & `dom0` Memory**: Vates recommends a **dedicated 10 GbE+ network** for DRBD replication traffic (avoiding the management NIC) and at least **16 GiB `dom0` RAM** for average pools (~100 volumes), scaling up for heavier I/O or volume counts ([Vates VMS Docs: XOSTOR](https://docs.vates.tech/products/add-ons/xostor/)).

### 3. Comparison: XCP-ng + XOSTOR vs. Cozystack (Talos + KubeVirt + LINSTOR)

| Dimension                | XCP-ng + Xen Orchestra + XOSTOR                                                                         | [Cozystack 1.8](../software-tools/cozystack-kubernetes-paas-talos-linstor-kubeovn.md) (Talos + KubeVirt) |
| ------------------------ | ------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| **Virtualization Layer** | Bare-metal Xen Type-1 hypervisor + XAPI                                                                 | Immutable Talos Linux + Kubernetes + KubeVirt                                                            |
| **Storage Replication**  | LINBIT LINSTOR + DRBD (`LinstorSR`, 2 TiB VHD cap until SMAPIv3)                                        | LINSTOR/DRBD or experimental `Blockstor` backend                                                         |
| **Primary Strength**     | Traditional VM-first operations, mature Xen Orchestra incremental backups, turnkey iSCSI/NFS/FC support | Unified Kubernetes + VM + managed DB PaaS API (`cozyplane` VPCs, Kamaji tenant clusters)                 |

## Relevance to Homelab & Self-Hosted Infrastructure

- **Homelab Threadripper / 3-Node Cluster**: If running mixed legacy OS VMs with low-friction snapshot backups, XCP-ng 8.3 LTS + NFS/iSCSI (16 TiB QCOW2) or 3-node XOSTOR (with dedicated 10G+ DRBD link) is rock-solid; if Kubernetes-native multi-tenancy and GitOps are primary, Cozystack on Talos consolidates both containers and VMs under one control plane.

## Related Catalog Entries

- [Cozystack 1.8: Kubernetes PaaS on Talos, LINSTOR & `cozyplane`](../software-tools/cozystack-kubernetes-paas-talos-linstor-kubeovn.md)
- [Kube-OVN CNI & Kubernetes VPC Multi-Tenancy (Starter Draft)](../software-tools/kube-ovn-cni-kubernetes-vpc-multitenancy.md)

## Sources

- [Vates VMS Documentation — XOSTOR (Jul 30, 2026)](https://docs.vates.tech/products/add-ons/xostor/)
- [Vates VMS Documentation — Storage Ecosystem & QCOW2 16 TiB GA (Jul 26, 2026)](https://docs.vates.tech/compatible-solutions/storage-ecosystem/)
- [Vates — XOSTOR Hyperconverged Storage Overview](https://vates.tech/van/vates/solutions/xostor-akt8xvdcaikvb73w6tuygfwq)
