---
slug: xcpng-83-lts-dec-2026-live-leaf-coalesce-xostor-linstor-drbd-and-rolling-pool-updates-2026
title: "XCP-ng 8.3 LTS (Aug–Dec 15, 2026 Updates): QCOW2 Live Leaf Coalesce, 10x Faster SR Scans, XOSTOR (LINSTOR/DRBD) & Rolling Pool Update Discipline"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - xcpng-83-lts-xostor-linstor-drbd-vs-talos-baremetal-for-homelab.md
---

# `XCP-ng 8.3` LTS (Aug–Dec 15, 2026 Updates): `QCOW2` Live Leaf Coalesce, `10x` Faster SR Scans, `XOSTOR` (`LINSTOR`/`DRBD`) & Rolling Pool Update Discipline

## Summary

Between **August 18 and December 15, 2026**, **`XCP-ng 8.3` LTS** shipped major storage and control-plane upgrades directly targeting hyperconverged **`XOSTOR` (`LINSTOR` + `DRBD`)** and `QCOW2` pools: **Live Leaf Coalesce for `QCOW2`** (eliminating blocking I/O and temporary-snapshot "bump in size" failures on block SRs), **`10x` faster SR scans** (`3 min 20 s -> 20 s` on 20,000 VDIs), **per-VDI target image format selection (`qcow2`/`vhd`/`raw`) during live migration**, faster `LINSTOR` SR operations, and tighter `/var/lib/linstor.d/db` backup scoping.

## Architecture & Evolution

- **Storage Engine Breakthroughs (Aug 18 & Dec 15, 2026)**:
  - **Live Leaf Coalesce (`QCOW2`)**: Previously, coalescing a deleted snapshot's active leaf disk required creating a temporary snapshot first—frequently failing under heavy writes ("bump in size") and reserving extra space on block-based SRs. `XCP-ng 8.3` now coalesces active `QCOW2` leaves live without blocking disk access or extra temporary snapshots!
  - **`10x` Faster File-SR Scans**: Cut scanning 20,000 empty VDIs on an NVMe EXT SR from `3 min 20 s` to `20 s`, massively improving XAPI responsiveness across EXT/XFS/NFS SRs.
  - **`XOSTOR` (`LINBIT` `LINSTOR` + `DRBD`)**: Aug 2026 accelerated `LINSTOR` SR operations; Dec 15, 2026 scoped `sm` database backups strictly to `/var/lib/linstor.d/db`.
- **XAPI Live-Migration Format Conversion**:
  - `xe vm-migrate` and `xe vdi-pool-migrate` now accept `image-format:<VDI-UUID>=qcow2|vhd|raw` to convert disk formats on the fly during live pool migration.

## Design Trade-Offs & Failure Modes

- **Strict Rolling Pool Update Rule**: Bulk-updating all hosts before rebooting causes XAPI software/local-state mismatches that **block VM live migration** (recoverable via `xe-toolstack-restart`). Always use Xen Orchestra's **Rolling Pool Update** (pool master first: disable -> evacuate -> update -> reboot -> next host), and follow extra `LINSTOR` precautions on `XOSTOR` pools!

## Cross-Platform, Wasm & Android Implications

- Runs bare-metal on `x86_64` servers (like Threadripper homelab nodes), providing clean hardware-isolated VMs for `Talos Linux` Kubernetes nodes, NixOS builders, and GPU-passthrough workloads.

## Concrete Relevance to `developing-today/code`

- **Homelab Hypervisor Architecture**: Compare **[`XCP-ng 8.3` LTS + `XOSTOR` (`LINSTOR`/`DRBD`) vs. bare-metal `Talos Linux` for Threadripper homelab](xcpng-83-lts-xostor-linstor-drbd-vs-talos-baremetal-for-homelab.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `QCOW2` Live Leaf Coalesce (no temporary snapshot / no "bump in size" write failure), `3 min 20 s -> 20 s` 20,000-VDI NVMe EXT SR scan speedup, `image-format:<VDI-UUID>` live-migration flag, Rolling Pool Update master-first rule + `xe-toolstack-restart` recovery, and Dec 15, 2026 `XOSTOR` `sm` `/var/lib/linstor.d/db` backup fix are verified from `xcp-ng.org/blog/` (Aug 18 & Dec 15, 2026).

## Primary Citations

- [`XCP-ng` Blog — December 2026 Updates #1 for `XCP-ng 8.3` LTS (`XOSTOR`/`LINSTOR`, Dec 15, 2026)](https://xcp-ng.org/blog/2026/12/15/december-2026-updates-1-for-xcp-ng-8-3-lts/)
- [`XCP-ng` Blog — August 2026 Updates #1 for `XCP-ng 8.3` LTS (Live Leaf Coalesce, `10x` SR Scan, `LINSTOR` & Rolling Pool Updates, Aug 18, 2026)](https://xcp-ng.org/blog/2026/08/18/august-2026-updates-1-for-xcp-ng-8-3-lts/)
