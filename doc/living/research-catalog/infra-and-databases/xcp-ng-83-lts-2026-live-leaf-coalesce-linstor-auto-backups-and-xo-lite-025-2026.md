---
slug: xcp-ng-83-lts-2026-live-leaf-coalesce-linstor-auto-backups-and-xo-lite-025-2026
title: "XCP-ng 8.3 LTS (Aug–Oct 2026 Updates): Live Leaf Coalesce for QCOW2, Automated LINSTOR DB Backups, 2.5x Faster Storage Migration & XO Lite 0.25"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - xcp-ng-83-linstor-auto-backup-vs-talos-hypervisor-115-homelab.md
---

# `XCP-ng 8.3 LTS` (Aug–Oct 2026 Updates): Live Leaf Coalesce for `QCOW2`, Automated `LINSTOR` DB Backups, `2.5x` Faster Storage Migration & `XO Lite 0.25`

## Summary

The August and October 2026 cumulative updates for **`XCP-ng 8.3 LTS`** deliver major storage and hyperconverged reliability breakthroughs: **live leaf coalesce for `QCOW2`** (merging deleted snapshots without blocking disk access or reserving extra snapshot space), **10x faster `QCOW2` SR scans** (`3 min 20 s -> 20 s` across 20,000 VDIs), **2–2.5x faster storage migration**, **automatic `LINSTOR` database backups** stored on both the pool master and the `DRBD` volume after every major operation, AMD GPU passthrough XAPI fixes, and **`XO Lite 0.25.0`**.

## Architecture & Evolution

- **Storage & `QCOW2` Overhaul (Aug & Oct 2026)**:
  - **Live Leaf Coalesce**: Previously, XCP-ng created a temporary snapshot to coalesce an active disk, causing occasional _"bump in size"_ failures under heavy writes and extra block-SR space reservations. Live leaf coalesce merges directly without blocking guest I/O.
  - **Faster SR Scans & Storage Migration**: EXT/XFS/NFS `QCOW2` SR scans dropped from `3 min 20 s` to `20 s` on 20,000 empty VDIs (NVMe); Oct 2026 cut storage migration times by **2–2.5x** and improved large `QCOW2` disk throughput.
  - **Live-Migration Format Selection**: `xe vm-migrate` / `xe vdi-pool-migrate` now accept `image-format:<VDI-UUID>=<qcow2|vhd|raw>`.
- **`LINSTOR` + `DRBD` Hyperconverged Resilience (Oct 5, 2026)**:
  - Automatically backs up the `LINSTOR` controller database regularly and after every major operation to both the pool master and the replicated `DRBD` volume—directly mitigating `LINSTOR` DB corruption risks.
  - Fixed SR creation when a volume group is missing on one host, fixed `RAW` volume creation, and replaced opaque traces for missing resource definitions with explicit errors.
- **Host & Guest Control Plane**:
  - `XO Lite 0.25.0` adds network/bond creation, PIF rescans, and a VM VDIs side panel directly on-host without deploying full Xen Orchestra.
  - NVMe multi-namespace `/dev/disk/by-id/nvme-<model>_<serial>_<namespace>` symlinks prevent passthrough target drift; Windows Guest Tools `9.2.385` fixes an in-memory snapshot corruption bug.

## Design Trade-Offs & Failure Modes

- **Strict Rolling Pool Update Discipline**: Updating all hosts before rebooting breaks live VM migration due to software/state mismatch; operators _must_ follow Rolling Pool Update order (pool master first: disable -> evacuate -> update -> reboot -> next host) and follow extra manual steps when `LINSTOR` is attached.

## Cross-Platform, Wasm & Android Implications

- Xen + XAPI runs on x86-64 bare-metal servers (ideal for Threadripper homelab nodes running mixed Linux/NixOS/Windows VMs with GPU passthrough).

## Concrete Relevance to `developing-today/code`

- **Homelab Virtualization**: Compare **[`XCP-ng 8.3 LTS` + `LINSTOR` auto-backups vs. `Talos Hypervisor 1.15` for the Threadripper homelab](xcp-ng-83-linstor-auto-backup-vs-talos-hypervisor-115-homelab.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Aug 18, 2026 (`QCOW2` live leaf coalesce, `3m 20s -> 20s` SR scan on 20,000 VDIs, `image-format` migration CLI, Rolling Pool Update warning) and Oct 5, 2026 (`2–2.5x` storage migration speedup, automatic `LINSTOR` DB backups on master + DRBD, AMD GPU passthrough option, NVMe per-namespace symlinks, Windows Guest Tools `9.2.385`, `XO Lite 0.25.0`) are verified from `xcp-ng.org/blog/`.

## Primary Citations

- [XCP-ng Blog — October 2026 Updates #1 for `XCP-ng 8.3 LTS` (`LINSTOR` Auto-Backups, `2.5x` Migration, `XO Lite 0.25`, Oct 5, 2026)](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/)
- [XCP-ng Blog — August 2026 Updates #1 for `XCP-ng 8.3 LTS` (Live Leaf Coalesce, `10x` SR Scan, Rolling Updates, Aug 18, 2026)](https://xcp-ng.org/blog/2026/08/18/august-2026-updates-1-for-xcp-ng-8-3-lts/)
