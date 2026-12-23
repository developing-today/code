---
slug: xcp-ng-83-linstor-auto-backup-vs-talos-hypervisor-115-homelab
title: "Evaluating XCP-ng 8.3 LTS + LINSTOR Auto-Backups vs. Talos Hypervisor 1.15 for Threadripper Homelab"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - xcp-ng-83-lts-2026-live-leaf-coalesce-linstor-auto-backups-and-xo-lite-025-2026.md
  - talos-linux-114-to-115-hypervisor-and-kubernetes-136-dra-user-namespaces-ga-2026.md
---

# Evaluating `XCP-ng 8.3 LTS` + `LINSTOR` Auto-Backups vs. `Talos Hypervisor 1.15` for Threadripper Homelab

## Starter Summary

Compares [`XCP-ng 8.3 LTS` (live leaf coalesce, automated `LINSTOR` DB backups, `XO Lite 0.25`)](xcp-ng-83-lts-2026-live-leaf-coalesce-linstor-auto-backups-and-xo-lite-025-2026.md) against [`Talos Hypervisor 1.15` declarative KVM VMs](talos-linux-114-to-115-hypervisor-and-kubernetes-136-dra-user-namespaces-ga-2026.md) for the Threadripper homelab cluster.

## Key Questions for `r2` Promotion

1. **GPU Passthrough**: Test AMD/NVIDIA GPU passthrough stability on `XCP-ng 8.3` (Oct 2026 XAPI fix) vs. `Talos 1.15` KVM.
2. **Backup & Live Migration**: Verify `XCP-ng` Rolling Pool Update + `LINSTOR` recovery against `Talos Hypervisor` GA maturity.

## Primary Citations

- [XCP-ng Blog — October 2026 Updates #1 (Oct 5, 2026)](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/)
