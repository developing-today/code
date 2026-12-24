---
slug: drbd-935-linstor-and-linbit-sds-nov-2026-quorum-tiebreaker-handoff-nvme-of-gateways-and-drbd-reactor-ha-2026
title: "DRBD 9.3.5, LINSTOR & LINBIT SDS (Nov 2026): Dynamic Diskless Tiebreaker Quorum Handoff, DRBD Reactor HA Failover & iSCSI/NFSv4/NVMe-oF Gateways"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - drbd-935-linstor-tiebreaker-quorum-and-nvme-of-for-talos-homelab.md
  - xcp-ng-83-lts-2026-updates-and-90-alpha-dec-2026-qcow2-live-leaf-coalesce-linstor-db-auto-backup-and-amd-gpu-passthrough-2026.md
---

# `DRBD 9.3.5`, `LINSTOR` & `LINBIT` SDS (Nov 2026): Dynamic Diskless Tiebreaker Quorum Handoff, `DRBD Reactor` HA Failover & `iSCSI`/`NFSv4`/`NVMe-oF` Gateways

## Summary

As of **November 2026** (**`DRBD 9.3.5`** kernel driver released **November 18, 2026** alongside `LINSTOR`, `DRBD Reactor`, and `LINBIT VSAN`), LINBIT's shared-nothing Linux block-replication stack pairs kernel-level synchronous mirroring with **quorum-enforced split-brain prevention**, **seamless diskless tiebreaker handoff** during Kubernetes/hypervisor failovers, and HA storage gateways exposing **`iSCSI`**, **`NFS v4`**, and **`NVMe-oF` (`NVMe/TCP`)** across Kubernetes, `XCP-ng` (`XOSTOR`), Proxmox, OpenStack, and CloudStack.

## Architecture & Evolution

- **Core Stack (`DRBD 9.3.5` + `LINSTOR` + `DRBD Reactor`)**:
  - **`DRBD 9.3.x`** (`drbd-9.3.5.tar.gz`, Nov 18, 2026; `drbd-9.3.3` Jul 1, 2026): Multi-node (>2) Linux kernel block replication driver with majority quorum.
  - **`LINSTOR`**: Control plane managing LVM/ZFS thin pools, `DRBD` resource definitions, and CSI/hypervisor volume placement (also ships `LINBIT SDS for Windows 1.0.4`).
  - **`DRBD Reactor` & `LINBIT VSAN`**: Automated HA failover daemon exposing replicated `DRBD` volumes over `iSCSI`, `NFS v4`, or `NVMe/TCP` (`NVMe-oF`).
- **Dynamic Diskless Tiebreaker Quorum Handoff**:
  - In a 2-diskful + 1-diskless-tiebreaker cluster (`A`, `B`, `C`), `DRBD 9` tracks which disconnected peer lacks quorum—so even if tiebreaker `B` later disconnects after `C` is already known quorumless, the surviving primary retains quorum safely.
  - When a primary crashes and Kubernetes/`LINSTOR` attaches a new diskless compute node `D` to promote the workload, `LINSTOR` recognizes `D` now satisfies tiebreaker duties and removes redundant tiebreaker `B` **without dropping quorum** (fixing a classic older-DRBD failover outage).

## Design Trade-Offs & Failure Modes

- **Simultaneous Dual-Link Loss**: Because `DRBD` detects broken peer links sequentially, a diskful node that loses _both_ peer connections concurrently must forfeit quorum to guarantee zero split-brain—always separate replication traffic onto redundant or bonded NICs.
- **Open-Source Source vs. Prebuilt Subscription**: `DRBD` and `LINSTOR` source code is open source, while LINBIT's subscription provides prebuilt kernel packages and enterprise support (on Kubernetes/Talos, the open-source **Piraeus Operator** + Talos `drbd` system extension provides the community path).

## Cross-Platform, Wasm & Android Implications

- Bare-metal Linux kernel (`x86_64`/`aarch64`) storage substrate for stateful Kubernetes (`PostgreSQL`/`SpiceDB`/`NATS`) and `XCP-ng` (`XOSTOR`) pools.

## Concrete Relevance to `developing-today/code`

- **Homelab HA Storage**: Design **[a 3-node `DRBD 9.3.5` + `LINSTOR` tiebreaker quorum & `NVMe/TCP` layout for `Talos` homelab nodes](drbd-935-linstor-tiebreaker-quorum-and-nvme-of-for-talos-homelab.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `drbd-9.3.5.tar.gz` (Nov 18, 2026), `drbd-9.3.3.tar.gz` (Jul 1, 2026), `python_linstor-1.29.1`, `LINBIT SDS for Windows 1.0.4`, `DRBD Reactor` + `iSCSI`/`NFS v4`/`NVMe-oF` (`NVMe/TCP`) gateways, and the dynamic diskless tiebreaker handoff quorum protocol are verified directly from `linbit.com/downloads/` and `linbit.com/blog/drbd-quorum-implementation-updates/`.

## Primary Citations

- [LINBIT Downloads — `DRBD 9.3.5` (Nov 18, 2026), `LINSTOR`, `DRBD Reactor` & `NVMe-oF`/`iSCSI`/`NFSv4` Gateways](https://linbit.com/downloads/)
- [LINBIT Blog — `DRBD 9` Quorum & Dynamic Diskless Tiebreaker Handoff](https://linbit.com/blog/drbd-quorum-implementation-updates/)
