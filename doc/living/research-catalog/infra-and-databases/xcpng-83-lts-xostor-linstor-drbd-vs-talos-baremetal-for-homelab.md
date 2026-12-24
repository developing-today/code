---
slug: xcpng-83-lts-xostor-linstor-drbd-vs-talos-baremetal-for-homelab
title: "Comparing XCP-ng 8.3 LTS + XOSTOR (LINSTOR/DRBD) vs. Bare-Metal Talos Linux for Threadripper Homelab"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - xcpng-83-lts-dec-2026-live-leaf-coalesce-xostor-linstor-drbd-and-rolling-pool-updates-2026.md
---

# Comparing `XCP-ng 8.3` LTS + `XOSTOR` (`LINSTOR`/`DRBD`) vs. Bare-Metal `Talos Linux` for Threadripper Homelab

## Starter Summary

Evaluates running [`XCP-ng 8.3` LTS (`QCOW2` Live Leaf Coalesce + `XOSTOR` `LINSTOR`/`DRBD`)](xcpng-83-lts-dec-2026-live-leaf-coalesce-xostor-linstor-drbd-and-rolling-pool-updates-2026.md) beneath `Talos` VMs vs. bare-metal `Talos Linux` + `Piraeus`/`LINSTOR` on Threadripper cluster nodes.

## Key Questions for `r2` Promotion

1. **Live Migration & GPU Passthrough**: Map which nodes need VFIO GPU passthrough (pinned) vs. `XOSTOR` live-migratable control-plane VMs.
2. **Rolling Update Automation**: Script Xen Orchestra Rolling Pool Updates with `LINSTOR` quorum checks.

## Primary Citations

- [`XCP-ng` Blog — `XCP-ng 8.3` LTS Updates (Dec 15, 2026)](https://xcp-ng.org/blog/2026/12/15/december-2026-updates-1-for-xcp-ng-8-3-lts/)
