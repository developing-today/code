---
slug: talos-v113-image-factory-and-cache-serve-for-threadripper-k8s
title: "Designing a Talos v1.13+ Image Factory Schematic & talosctl image cache-serve Layout for Threadripper K8s"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - talos-linux-v112-to-v114-immutable-k8s-os-2026-tpm-pcrs-image-cache-serve-and-atomic-ab-upgrades-2026.md
---

# Designing a `Talos v1.13+` Image Factory Schematic & `talosctl image cache-serve` Layout for Threadripper K8s

## Starter Summary

Applies [`Talos Linux v1.12`–`v1.14` (atomic A/B upgrades, `options.pcrs`, `talosctl image cache-serve`, Image Factory extensions)](talos-linux-v112-to-v114-immutable-k8s-os-2026-tpm-pcrs-image-cache-serve-and-atomic-ab-upgrades-2026.md) to bare-metal/VM Threadripper Kubernetes nodes.

## Key Questions for `r2` Promotion

1. **Extension Set**: Pin exact Image Factory extensions (`drbd`, GPU drivers, `iscsi-tools`, `qemu-guest-agent`) for `XCP-ng` vs. bare metal.
2. **Upgrade Cadence**: Automate scheduled A/B upgrades so clusters stay within Sidero's two-latest-minor security window.

## Primary Citations

- [GitHub — `siderolabs/talos` `v1.12.0` (`#12469`)](https://github.com/siderolabs/talos/discussions/12469)
