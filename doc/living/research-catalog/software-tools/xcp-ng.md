# XCP-ng Hypervisor & Xen Orchestra Virtualization Stack

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `software-tool`
- **Lane:** `lane-4` (`databases-authz-infra`)
- **Tracking Issue(s):** `#1817`, `#6066`, `#20785`
- **Related Entries:** [`cozystack-talos-kubernetes.md`](cozystack-talos-kubernetes.md), [`drbd-linbit-linstor.md`](drbd-linbit-linstor.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

**XCP-ng** is an open-source, turnkey Type-1 hypervisor distribution built on the **Xen Project** hypervisor and XAPI management stack (forked from Citrix XenServer and maintained by Vates). Paired with **Xen Orchestra (XO)** for web-based fleet management, live migration, and incremental delta/continuous-replication backups, it targets production VM virtualization clusters and homelab/edge infrastructure.

## 2. Architecture / Mechanics / Specification

- **Xen Type-1 Architecture**: Privileged `dom0` control domain manages hardware drivers and XAPI while isolated `domU` guests run via HVM/PVH hardware virtualization.
- **Storage Repositories (SRs)**: Supports local LVM/ext4/ZFS, NFS, iSCSI, and hyperconverged replicated block storage via **XOSTOR** (powered by **LINBIT LINSTOR + DRBD9**).
- **Pending deep research**: XCP-ng 8.3 LTS feature set & kernel/Xen versions, XOSTOR (LINSTOR/DRBD) vs Ceph/Proxmox VE vs KubeVirt-on-Talos trade-offs, PCIe/GPU passthrough on AMD Threadripper platforms, and Xen Orchestra backup/DR automation (built from source vs Vates appliance).

## 3. State of the Art & Prior Art

Comparable to Proxmox VE (KVM), VMware ESXi, and KubeVirt (on Talos/Cozystack). Strengths: mature Xen isolation, turnkey clustering, and strong built-in incremental backup/DR via Xen Orchestra. Trade-offs: separate hypervisor paradigm from Kubernetes-native workloads (requiring VMs to host K8s nodes rather than running pods directly on bare-metal Talos).

## 4. Related Entities for Recursive Discovery

- [`drbd-linbit-linstor.md`](drbd-linbit-linstor.md) — Powers XCP-ng's XOSTOR hyperconverged storage.
- [`cozystack-talos-kubernetes.md`](cozystack-talos-kubernetes.md) — Bare-metal Talos + KubeVirt alternative to running Kubernetes inside XCP-ng VMs.
- `proxmox-ve-vs-xcp-ng-vs-kubevirt` (queued).

## Supplemental: Relevance to `developing-today/code`

- Relevant as a comparative hypervisor baseline for the basement Threadripper cluster (`#1817`, `#1810`, `#6066`) — specifically evaluating whether bare-metal **Talos + Cozystack (KubeVirt)** eliminates an unnecessary virtualization layer vs. running **XCP-ng** underneath for non-Kubernetes appliances and VM snapshots.
