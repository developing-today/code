---
slug: talos-hypervisor-omni-115
title: "Talos Hypervisor & Omni 1.15: Config-Patch VMs on Immutable Talos Linux"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - cozystack-16-talos-115-blockstor-private-cloud.md
  - xcpng-83-lts-xostor-linstor-xo6-2026.md
---

# Talos Hypervisor & Omni 1.15: Config-Patch VMs on Immutable Talos Linux

## Starter Summary

Introduced alongside **Talos Omni 1.15** (December 17, 2026) and **Talos Linux 1.15**, **Talos Hypervisor** enables running and managing virtual machines directly on immutable Talos Linux machines via declarative machine config patches—with Omni 1.15 exposing VM lifecycle controls (start, stop, reboot, force stop), CPU/memory/address telemetry, serial console logs, and VNC access via the Omni API alongside container and Kubernetes views.

## Key Questions for `r2` Promotion

1. **Underlying VMM & Isolation**: Does Talos Hypervisor use QEMU/KVM, Cloud Hypervisor, or Firecracker under the hood, and how are PCIe/GPU passthrough and storage volumes configured in machine config patches?
2. **Comparison to KubeVirt & XCP-ng**: When is Talos Hypervisor preferable to [Cozystack/KubeVirt](cozystack-16-talos-115-blockstor-private-cloud.md) or [XCP-ng 8.3 LTS](xcpng-83-lts-xostor-linstor-xo6-2026.md) for homelab and edge nodes?
3. **Config Contract & Fleet Operations**: How do Omni 1.15's beta Talos config-contract upgrades, pre-apply validation locks, and rolling etcd CA rotation behave on mixed bare-metal + VM fleets?

## Primary Citations

- [New in Talos Omni 1.15](https://www.siderolabs.com/blog/new-in-talos-omni-1-15)
