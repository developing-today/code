---
slug: talos-v114-image-factory-and-sandboxd-upgrade-plan-for-homelab
title: "Talos Linux v1.14 Image Factory, sandboxd & Omni Upgrade Plan for the Homelab Cluster"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - talos-linux-v112-to-v114-and-v115-alpha-2026-sandboxd-image-factory-only-installers-lockdown-integrity-and-omni-version-floor-2026.md
---

# `Talos Linux v1.14` `Image Factory`, `sandboxd` & `Omni` Upgrade Plan for the Homelab Cluster

## Starter Summary

Applies [`Talos Linux v1.14` (`sandboxd`, `Image Factory`-only installers, `lockdown=integrity`, K8s `1.33`–`1.37`)](talos-linux-v112-to-v114-and-v115-alpha-2026-sandboxd-image-factory-only-installers-lockdown-integrity-and-omni-version-floor-2026.md) to the Threadripper homelab upgrade runbook.

## Key Questions for `r2` Promotion

1. **Schematic Migration**: Replace any `ghcr.io/siderolabs/installer` references with pinned `factory.talos.dev` schematic IDs bundling `drbd` + GPU extensions.
2. **Sequential Minor Stepping**: Automate minor-by-minor `talosctl upgrade` checks before `Omni` upgrades.

## Primary Citations

- [Sidero Labs Docs — `Talos Linux v1.14` Support Matrix](https://docs.siderolabs.com/talos/v1.14/getting-started/support-matrix)
