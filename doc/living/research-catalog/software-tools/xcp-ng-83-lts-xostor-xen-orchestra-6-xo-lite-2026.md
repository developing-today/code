---
slug: xcp-ng-83-lts-xostor-xen-orchestra-6-xo-lite-2026
title: "XCP-ng 8.3 LTS (XOSTOR GA), Xen Orchestra 6.0 & XO Lite 0.24 (2025–2026): Open-Source Xen Virtualization"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - xostor-vs-ceph-vs-linstor-homelab-clusters.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# `XCP-ng 8.3 LTS` (`XOSTOR` GA), `Xen Orchestra 6.0` & `XO Lite 0.24` (2025–2026): Open-Source Xen Virtualization

## Summary

On **June 16, 2025**, **XCP-ng `8.3`** transitioned to a **Long-Term Support (LTS)** release alongside official support for **`XOSTOR`** (LINSTOR/DRBD hyperconverged storage), followed by **`Xen Orchestra 6.0`** (Dec 2025) and ongoing 2026 LTS maintenance updates (`XO Lite 0.24.0`, Aug 2026)—cementing XCP-ng as a mature, open-source VMware/ESXi alternative with persistent PCI-passthrough upgrades, IPv6 netboot, and built-in host web management.

## Architecture & Evolution

- **XCP-ng `8.3 LTS` Core Improvements (`docs.xcp-ng.org`, updated Oct 2026)**:
  - **Hyperconverged Storage (`XOSTOR`)**: Officially supported on updated `8.3 LTS` pools since June 16, 2025 (with a documented upgrade path from `8.2.1` + XOSTOR), built atop LINBIT LINSTOR/DRBD.
  - **Management Ecosystem**: **`Xen Orchestra 6.0`** (Dec 2025) for full pool orchestration/backups, **`XO Lite 0.24.0`** (Aug 2026) embedded directly on each host via XAPI's web server (with fixed SVG MIME types), and the cross-platform `XenAdminQt` community client.
  - **Upgrade & Hardware Reliability**:
    - Persists `xen-pciback.hide` boot parameters across upgrades (huge win for GPU/NVMe PCI passthrough).
    - Preserves `/etc/multipath/conf.d/custom.conf` across updates while warning against editing `/etc/multipath.conf` directly.
    - Enforces host TLS certificate keys **`>= 2048` bits** during upgrades, adds IPv6 installer + VM network booting, ports nearly all Python tooling to Python 3, upgrades `smartmontools` to v7 (JSON XAPI disk-health plugin for XO), and handles leftover ZFS metadata cleanly during installs.

## Design Trade-Offs & Failure Modes

- **Nested Virtualization Still Flawed**: Nested virtualization returned in `8.3` at `8.2` parity, but XCP-ng explicitly warns it remains flawed with no guarantees—avoid relying on nested hypervisors inside XCP-ng VMs.
- **BIOS vs. UEFI Upgrade Guardrails**: Mixed Legacy BIOS/UEFI upgrades trigger early warnings; host certs under 2048 bits block upgrades until regenerated.

## Cross-Platform, Wasm & Android Implications

- `Xen Orchestra 6.0` and `XO Lite` provide browser-native pool/host administration accessible from desktop and mobile browsers without Windows-only `XCP-ng Center`.

## Concrete Relevance to `developing-today/code`

- **Homelab Threadripper Virtualization**: `XCP-ng 8.3 LTS` + `XOSTOR` + persistent `xen-pciback.hide` PCI passthrough offers a rock-solid Type-1 Xen hypervisor tier for running isolated Talos Linux / NixOS VMs, GPU passthrough workloads, and snapshot-backed test environments.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: XCP-ng `8.3` LTS transition and `XOSTOR` official support (`2025-06-16`), `Xen Orchestra 6.0` (`2025-12-18`), `XO Lite 0.24.0` (`2026-08-18`), persistent `xen-pciback.hide`, `/etc/multipath/conf.d/custom.conf`, `< 2048`-bit cert upgrade block, IPv6 installer/netboot, Python 3 port, `smartmontools 7` JSON XAPI plugin, and experimental/no-guarantee nested virtualization are verified from `docs.xcp-ng.org`, `xcp-ng.org/blog`, and `xen-orchestra.com/blog`.

## Primary Citations

- [XCP-ng Docs — `XCP-ng 8.3 LTS` Release Notes & `XOSTOR` Status (Updated Oct 11, 2026)](https://docs.xcp-ng.org/releases/release-8-3/)
- [XCP-ng Blog — August 2026 Updates #1 for `XCP-ng 8.3 LTS` (`XO Lite 0.24.0`)](https://xcp-ng.org/blog/2026/08/18/august-2026-updates-1-for-xcp-ng-8-3-lts/)
- [Xen Orchestra Blog — `Xen Orchestra 6.0` Announcement (Dec 18, 2025)](https://xen-orchestra.com/blog/xen-orchestra-6-0/)
