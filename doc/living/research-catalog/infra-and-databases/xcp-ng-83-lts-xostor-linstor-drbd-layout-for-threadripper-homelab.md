---
slug: xcp-ng-83-lts-xostor-linstor-drbd-layout-for-threadripper-homelab
title: "Architecting an XCP-ng 8.3 LTS + XOSTOR (LINSTOR/DRBD) 3-Node Layout for Threadripper Homelab"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - xcp-ng-83-lts-and-xostor-linstor-drbd-2026-live-leaf-coalesce-auto-db-backups-and-xo-lite-2026.md
---

# Architecting an `XCP-ng 8.3 LTS` + `XOSTOR` (`LINSTOR`/`DRBD`) 3-Node Layout for Threadripper Homelab

## Starter Summary

Translates [`XCP-ng 8.3 LTS` + `XOSTOR` (`LINSTOR`/`DRBD`, Live Leaf Coalesce, auto `LINSTOR` DB backups, `XO Lite 0.25`)](xcp-ng-83-lts-and-xostor-linstor-drbd-2026-live-leaf-coalesce-auto-db-backups-and-xo-lite-2026.md) into a concrete bare-metal Threadripper virtualization + GPU-passthrough design.

## Key Questions for `r2` Promotion

1. **Replication Network & NVMe Tiering**: Size dedicated 10GbE/25GbE `DRBD` replication NICs and thin-LVM/ZFS backing pools for `XOSTOR`.
2. **GPU Passthrough & Rolling Updates**: Document PCIe GPU passthrough for `ComfyUI` VMs alongside `XCP-ng` Rolling Pool Update runbooks.

## Primary Citations

- [XCP-ng Blog — October 2026 Updates #1 for `XCP-ng 8.3 LTS`](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/)
