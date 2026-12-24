---
title: "Piraeus / LINSTOR Operator 2.12 (DRBD 9.3.4) & XCP-ng 8.3 LTS / XOSTOR Late-2026 Refresh"
lane: "databases-authz-infra"
batch: "lane4-b065"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
tags:
  - "linstor"
  - "drbd"
  - "piraeus"
  - "xcp-ng"
  - "xostor"
  - "talos"
  - "refresh"
---

# Piraeus / LINSTOR Operator `2.12` (`DRBD 9.3.4`) & XCP-ng `8.3 LTS` / XOSTOR Late-2026 Refresh

## Executive Summary

This refresh updates our prior [LINSTOR 1.35.2 / DRBD 9.3.4 / Piraeus 2.11](./linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026.md), [DRBD 9.3.5 & LINSTOR Quorum](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md), and [XCP-ng 8.3 LTS Dec 2026 Hardening](./xcpng-83-lts-dec-2026-xen-417-amd-idle-http-nbd-transfer-and-xostor-hardening-2026.md) notes with late-2026 **Piraeus / LINSTOR Operator `2.12.x`** and **XCP-ng `8.3 LTS` November 2026 Update #4** milestones:

1. **Piraeus / LINSTOR Operator `2.12.0`+ (Sep–Nov 2026)**: Bumps minimum Kubernetes to **`v1.30`**, ships **`LINSTOR 1.35.3`**, **`LINSTOR CSI 1.13.2`**, **`DRBD 9.3.4`** (carrying `9.2.20` fixes preventing silent node divergence after reconnect or peer loss), and **`kTLS-utils 1.5.0`**, adds **shared LVM storage pools** (`lvmPool.sharedSpace` + optional `lvmlockd`) so RWX block volumes for KubeVirt live migration no longer need a DRBD layer over shared storage, and automates Satellite/Controller TLS rotation ([Piraeus Operator Releases](https://github.com/piraeusdatastore/piraeus-operator/releases), [LINSTOR Operator 2.12.0](https://forums.linbit.com/t/linstor-operator-2-12-0/1276), [LINBIT RWX Blog](https://linbit.com/blog/creating-readwritemany-persistent-volumes-in-kubernetes-by-using-linstor/)).
2. **XCP-ng `8.3 LTS` Nov 25, 2026 Update #4 & Vates VMS**: Cuts **XOSTOR SR scan times by ~35%** (1m08s -> 44s on 950 VDIs), fixes premature removal of in-use diskless LINSTOR resources and `linstor-manager` `"cannot marshal"` errors, patches Windows Server 2025 HPET lost-interrupt VM lockups, and reflects Vates's July 2026 consolidation onto **Vates VMS** (with **NVIDIA vGPU still unsupported**) ([XCP-ng Nov 2026 Updates #4](https://xcp-ng.org/blog/2026/11/25/november-2026-updates-4-for-xcp-ng-8-3-lts/), [Vates Product Roadmap](https://docs.vates.tech/product-roadmap/), [VM Platform Ledger 2026](https://www.mrplanb.com/reports/vm-platform-ledger-2026/xcpng)).

## Delta Summary Across Piraeus/LINSTOR & XCP-ng/XOSTOR (Late 2026)

| Platform                       | Earlier 2026 Baseline                        | Late-2026 Verified State (Sep–Nov 2026)                                                                                                                     | Operational Takeaway                                                                     |
| ------------------------------ | -------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| **Piraeus / LINSTOR Operator** | `2.11` / K8s `< 1.30`                        | **`2.12.0`+**: K8s `>= 1.30`, `LINSTOR 1.35.3`, `CSI 1.13.2`, **`DRBD 9.3.4`** (silent-divergence fixes), `kTLS-utils 1.5.0`                                | Upgrade promptly for DRBD `9.3.4` reconnect safety and automated TLS cert rotation       |
| **KubeVirt RWX Block Storage** | DRBD layer required even on shared pools     | **`lvmPool.sharedSpace`** (+ `lvmlockd`): RWX block volumes skip DRBD on shared storage; `fsGroupPolicy: File` for RWX FS                                   | Lower write amplification for shared-storage KubeVirt live migration                     |
| **Operator Resilience**        | Manual pod placement / rootfs export bug     | Default pod anti-affinity spreading, `drbd-reactor` metrics-watchdog restart, `maxConcurrentEvacuations`, `/var/lib/linstor` `emptyDir`                     | Safer rolling upgrades and read-only rootfs compatibility on Talos Linux                 |
| **XCP-ng `8.3 LTS` / XOSTOR**  | Baseline XOSTOR scan & LINSTOR plugin quirks | **~35% faster XOSTOR SR scans** (1m08s -> 44s on 950 VDIs); fixed diskless resource removal, locking errors & `cannot marshal`; AMD EPYC & ConnectX-4 fixes | Meaningful reliability boost for XOSTOR pools, though XOSTOR Essential is €2,400/3 hosts |

Sources: [Piraeus Operator Releases](https://github.com/piraeusdatastore/piraeus-operator/releases), [LINSTOR Operator 2.12.0](https://forums.linbit.com/t/linstor-operator-2-12-0/1276), [XCP-ng Nov 2026 Updates #4](https://xcp-ng.org/blog/2026/11/25/november-2026-updates-4-for-xcp-ng-8-3-lts/), [Vates Pricing](https://vates.tech/en/pricing-and-support/).

## Technical Deep Dive

### 1. Piraeus `2.12` + `DRBD 9.3.4` Hardening for Talos & KubeVirt

The `2.12` operator series resolves three painful day-2 Kubernetes storage bugs:

- **Silent-Divergence Protection (`DRBD 9.3.4`)**: Pulls in all `9.2.20` fixes addressing cases where DRBD nodes could silently diverge after a reconnect or peer loss ([LINSTOR Operator 2.12.0](https://forums.linbit.com/t/linstor-operator-2-12-0/1276)).
- **Zero-Downtime Certificate & Node Operations**: Satellite and Controller containers automatically restart to pick up rotated `internalTLS` / `apiTLS` certificates, `LinstorCluster.spec.maxConcurrentEvacuations` throttles evacuation storms, and `drbd-reactor` automatically restarts if its metrics endpoint stalls ([Piraeus Operator Releases](https://github.com/piraeusdatastore/piraeus-operator/releases)).
- **Read-Only Rootfs & Host LVM Merge**: Mounting an `emptyDir` at `/var/lib/linstor` fixes periodic LINSTOR Controller DB exports on read-only root filesystems, and Satellites now properly merge host `lvm.conf` / `lvmlocal.conf` and profiles—pairing cleanly with [KubeVirt v1.10 on Talos + LINSTOR](./kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md).

### 2. XCP-ng `8.3 LTS` Update #4 & Vates VMS Trade-Offs

XCP-ng's November 25, 2026 update delivers tangible storage and hardware fixes: fewer memory allocations in `tapdisk`'s NBD server, lower-notification polling mode, ~35% faster XOSTOR SR scans, Ubuntu 26.04 templates, AMD EPYC (Milan/Genoa/Bergamo/Siena) `2026-10-01` microcode, Mellanox ConnectX-4 RDMA registration fixes, and `r8125-module-alt 9.018.00` for 2.5G Realtek NICs ([XCP-ng Nov 2026 Updates #4](https://xcp-ng.org/blog/2026/11/25/november-2026-updates-4-for-xcp-ng-8-3-lts/)). Strategically, Vates consolidated standalone XO tiers into **Vates VMS** in July 2026 (with Terraform/Pulumi/Ansible and Kubernetes CSI/CCM drivers), while its public roadmap focuses on **Rust Linux Guest Tools 1.0**, Xen NUMA/vNUMA, AMD-SEV, PV-IOMMU, and AMD `virtio-gpu`—leaving **NVIDIA vGPU unsupported** ([Vates Vendor Landscape Guide 2026](https://vates.tech/assets/pdf/vendor-landscape-guide-2026.pdf), [Vates Product Roadmap](https://docs.vates.tech/product-roadmap/), [VM Platform Ledger 2026](https://www.mrplanb.com/reports/vm-platform-ledger-2026/xcpng)).

## Relevance to Homelab & `fleet`

- **Talos + Piraeus `2.12` Upgrade**: Pin Piraeus Operator `>= 2.12` (`LINSTOR 1.35.3`, `DRBD 9.3.4`) on Talos K8s `>= 1.30` and enable `maxConcurrentEvacuations` + automated `internalTLS` rotation; see [Piraeus `2.12` (`DRBD 9.3.4`) & XCP-ng `8.3` XOSTOR Upgrade Checklist for Homelab (Starter)](./piraeus-212-drbd-934-and-xcp-ng-83-xostor-checklist-starter.md).
- **GPU Workload Placement**: Keep NVIDIA GPU / vGPU workloads on Talos Kubernetes (DRA) or bare-metal Linux rather than XCP-ng (which supports full GPU passthrough but not NVIDIA vGPU).

## References

- [piraeusdatastore/piraeus-operator Releases — GitHub](https://github.com/piraeusdatastore/piraeus-operator/releases)
- [LINSTOR Operator 2.12.0 Announcement — LINBIT Community](https://forums.linbit.com/t/linstor-operator-2-12-0/1276)
- [Creating ReadWriteMany Persistent Volumes in Kubernetes Using LINSTOR — LINBIT Blog](https://linbit.com/blog/creating-readwritemany-persistent-volumes-in-kubernetes-by-using-linstor/)
- [November 2026 Updates #4 for XCP-ng 8.3 LTS](https://xcp-ng.org/blog/2026/11/25/november-2026-updates-4-for-xcp-ng-8-3-lts/)
- [Product Roadmap — Vates VMS Documentation](https://docs.vates.tech/product-roadmap/)
- [Vendor Landscape Guide 2026 — Vates](https://vates.tech/assets/pdf/vendor-landscape-guide-2026.pdf)
- [Vates Pricing & Support](https://vates.tech/en/pricing-and-support/)
- [VM Platform Ledger 2026: XCP-ng Scorecard](https://www.mrplanb.com/reports/vm-platform-ledger-2026/xcpng)
