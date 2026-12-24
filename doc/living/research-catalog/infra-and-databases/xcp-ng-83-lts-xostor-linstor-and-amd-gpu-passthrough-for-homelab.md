---
slug: xcp-ng-83-lts-xostor-linstor-and-amd-gpu-passthrough-for-homelab
title: "Evaluating XCP-ng 8.3 LTS + XOSTOR (LINSTOR) + AMD GPU Passthrough vs. Bare-Metal Talos for the Homelab"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - xcp-ng-83-lts-2026-updates-and-90-alpha-dec-2026-qcow2-live-leaf-coalesce-linstor-db-auto-backup-and-amd-gpu-passthrough-2026.md
---

# Evaluating `XCP-ng 8.3 LTS` + `XOSTOR` (`LINSTOR`) + AMD GPU Passthrough vs. Bare-Metal `Talos` for the Homelab

## Starter Summary

Weighs [`XCP-ng 8.3 LTS` (`QCOW2` Live Leaf Coalesce, `LINSTOR` auto-backups, AMD GPU passthrough, `9.0 Alpha`)](xcp-ng-83-lts-2026-updates-and-90-alpha-dec-2026-qcow2-live-leaf-coalesce-linstor-db-auto-backup-and-amd-gpu-passthrough-2026.md) against bare-metal `Talos Linux` on the Threadripper homelab cluster.

## Key Questions for `r2` Promotion

1. **GPU Virtualization Overhead**: Compare bare-metal `Talos` K8s `DRA` vs. `XCP-ng` PCIe passthrough for `ComfyUI` & multi-OS testing.
2. **Rolling Pool Update Automation**: Script Xen Orchestra Rolling Pool Updates with `LINSTOR` SR verification.

## Primary Citations

- [XCP-ng Official Blog — October 2026 Updates #1 for `8.3 LTS`](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/)
