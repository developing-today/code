---
slug: talos-linux-114-omni-private-ca-disk-topology-2026
title: "Talos Linux 1.13–1.15 & Talos Omni 1.14 (2026): First-Boot Private CA Trust, Per-Machine Upgrade Telemetry & Bare-Metal Disk Topology"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - ../crosscutting/security-fail-closed-jurisdictions.md
  - ../crosscutting/latency-ladder.md
---

# Talos Linux `1.13`–`1.15` & Talos Omni `1.14` (2026): First-Boot Private CA Trust, Per-Machine Upgrade Telemetry & Bare-Metal Disk Topology

## Summary

With **Talos Linux `1.13.0`** (Apr 27, 2026) and **`1.14.0`** (Sep 3, 2026) paired with **Talos Omni `1.14`** (Nov 24, 2026), Sidero Labs closed three long-standing bare-metal homelab and air-gapped operational gaps: **automatic first-boot Private CA injection** (`TrustedRootsConfig` into install media and configs for Talos `1.12+`), **per-machine live upgrade stage telemetry** (`draining`, `rebooting` on Talos `1.13+`), and **bare-metal disk topology visibility** (MD RAID, LVM, multipath, serial/firmware, volume failures, plus SMART health on Talos `1.15`).

## Architecture & Evolution

- **Talos Linux Release Cadence (`1.13` -> `1.14` -> `1.15`)**:
  - Immutable, API-driven Kubernetes OS with zero SSH/shell and declarative machine configs. `1.13.0` shipped April 27, 2026; `1.14.0` shipped September 3, 2026; `1.15` adds native SMART disk health reporting to Omni.
- **Talos Omni `1.14` (Nov 24, 2026)**:
  - **First-Boot Private CA Delivery**: Self-hosted Omni accepts `--trusted-roots-file` (`trustedRootsFile`) and automatically embeds the PEM bundle as a `TrustedRootsConfig` document across installation media, Image Factory install images (`Talos 1.12+`), infrastructure-provider join configs, `omnictl jointoken machine-config`, maintenance configs, and cluster machine configs—eliminating manual per-node CA patching in air-gapped/homelab environments.
  - **Per-Machine Upgrade Stage Visibility**: On `Talos 1.13+`, `omnictl cluster status` and the Omni UI expose exact per-node phases (`draining`, `rebooting`, progress messages) instead of opaque cluster-wide "upgrading" status.
  - **Bare-Metal Disk & Audit Telemetry**: Disks UI displays physical vs. virtual devices, MD software RAID arrays, LVM logical volumes, multipath layouts, serial numbers, firmware versions, SSD/HDD types, and volume failures; audit logs support filtering and sorting by client IP address.

## Design Trade-Offs & Failure Modes

- **Minimum Talos Version Skew**: First-boot `TrustedRootsConfig` requires `Talos 1.12+`, per-machine upgrade stage reporting requires `Talos 1.13+`, and SMART disk health requires `Talos 1.15+`—mixed-version fleets only get partial visibility until upgraded.
- **Self-Hosted Omni Upgrade Gate**: Sidero flags Urgent Upgrade Notes for self-hosted Omni `1.14` migrations; operators must back up Omni state before upgrading control-plane versions.

## Cross-Platform, Wasm & Android Implications

- Bare-metal/VM `x86_64` and `arm64` Linux infrastructure (`omnictl` CLI on Linux/macOS/Windows); pairs cleanly with Cloudflare/private-CA internal registries and air-gapped PXE/ISO installs.

## Concrete Relevance to `developing-today/code`

- **Homelab Threadripper & Bare-Metal `fleet` Nodes**: Omni `1.14`'s `--trusted-roots-file` eliminates the biggest TLS bootstrap headache when running a self-hosted Image Factory or internal Nix/OCI registry behind a private CA, while MD RAID/LVM/SMART disk visibility pairs directly with Piraeus/LINSTOR storage nodes.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Talos `1.13.0` (`2026-04-27`) and `1.14.0` (`2026-09-03`) release dates, Omni `1.14` (`2026-11-24`) per-machine upgrade telemetry (`Talos 1.13+`), `--trusted-roots-file` / `TrustedRootsConfig` (`Talos 1.12+`), MD/LVM/multipath disk topology, Talos `1.15` SMART health, and client-IP audit log filtering are documented in Sidero Labs' official support matrix and release blog.

## Primary Citations

- [Sidero Labs — Talos Linux v1.14 Support Matrix](https://docs.siderolabs.com/talos/v1.14/getting-started/support-matrix)
- [Sidero Labs — What is New in Talos Omni 1.14 (Nov 24, 2026)](https://www.siderolabs.com/blog/what-is-new-in-talos-omni-1-14)
