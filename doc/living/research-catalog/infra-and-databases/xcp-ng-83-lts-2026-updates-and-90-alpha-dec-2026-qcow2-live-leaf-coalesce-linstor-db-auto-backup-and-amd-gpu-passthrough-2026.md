---
slug: xcp-ng-83-lts-2026-updates-and-90-alpha-dec-2026-qcow2-live-leaf-coalesce-linstor-db-auto-backup-and-amd-gpu-passthrough-2026
title: "XCP-ng 8.3 LTS (Aug–Dec 2026) & 9.0 Alpha (Dec 2026): QCOW2 Live Leaf Coalesce, 10x Faster SR Scans, Automatic LINSTOR DB Backups, XO Lite 0.25 & AMD GPU Passthrough"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - xcp-ng-83-lts-xostor-linstor-and-amd-gpu-passthrough-for-homelab.md
  - blockstor-and-piraeus-linstor-drbd-for-kubernetes-and-talos-aug-2026.md
---

# `XCP-ng 8.3 LTS` (Aug–Dec 2026) & `9.0 Alpha` (Dec 2026): `QCOW2` Live Leaf Coalesce, `10x` Faster SR Scans, Automatic `LINSTOR` DB Backups, `XO Lite 0.25` & AMD GPU Passthrough

## Summary

Throughout **August–December 2026**, Vates' open-source Xen hypervisor **`XCP-ng 8.3 LTS`** delivered major storage and hyperconverged **`LINSTOR`/`XOSTOR`** upgrades—while launching **`XCP-ng 9.0 Alpha`** in **December 2026**. Key `8.3 LTS` breakthroughs include **Live Leaf Coalesce for `QCOW2`** (eliminating temporary snapshot "bump in size" failures), **`10x` faster file-SR scans** (`20,000` VDIs on NVMe EXT SR: `3m 20s` -> `20s`), **`2–2.5x` faster storage migration**, **automatic `LINSTOR` database backups** after every major operation (stored both on the pool master and on the `DRBD` DB volume), an **XAPI AMD GPU passthrough workaround**, and **`XO Lite 0.25.0`** alongside **`Xen Orchestra 6.0`**.

## Architecture & Evolution

- **Storage Stack Breakthroughs (Aug & Oct 2026 Updates)**:
  - **Live Leaf Coalesce (`QCOW2`)**: Merges deleted-snapshot chains into parent disks _without blocking disk I/O_ and without creating a temporary snapshot—reducing reserved block-SR space and eliminating heavy-write coalesce failures.
  - **Automatic `LINSTOR` (`XOSTOR`) DB Backups (Oct 5, 2026)**: Guards against `LINSTOR` metadata corruption by backing up the DB automatically both locally on the pool master and onto the replicated `DRBD` volume after every major operation, plus explicit missing-resource diagnostics and fixed RAW volume creation.
  - **Live Migration Target Format Selection (`XAPI`)**: `xe vm-migrate` / `xe vdi-pool-migrate` now accept `image-format:<VDI-UUID>=<qcow2|vhd|raw>`.
- **Control Plane, Networking & Hardware (Oct–Dec 2026)**:
  - **AMD GPU Passthrough Option**: XAPI added a dedicated VM flag mitigating known AMD GPU passthrough reset/init issues.
  - **Host-Side Guest IP Config**: `xe vif-configure-ipv4` / `xe vif-configure-ipv6` with updated Windows Guest Tools `9.2.385` (fixing in-memory snapshot data corruption).
  - **`XO Lite 0.25.0` & `Xen Orchestra 6.0`**: Built-in host UI now supports creating bonded/internal networks, PIF rescans, and VDI table inspection.

## Design Trade-Offs & Failure Modes

- **Strict Rolling Pool Update Ordering**: Vates explicitly warns _never_ to update all hosts first and reboot one by one—VMs will refuse to migrate due to toolstack/state mismatch. Always use Xen Orchestra's **Rolling Pool Update** (pool master first: disable -> evacuate -> update -> reboot -> next host; `xe-toolstack-restart` recovers if done out of order), and follow extra steps for `LINSTOR` SRs.
- **Template UUID & Viridian Changes (Oct 2026)**: AlmaLinux 8/9/10 templates switched to XenServer UUIDs/labels (`alma-8`, UEFI default) and `"Other install media"` disabled Viridian by default—audit automation and Windows VMs imported from other hypervisors.

## Cross-Platform, Wasm & Android Implications

- Bare-metal x86_64 (and emerging Arm) Type-1 Xen hypervisor hosting `Talos Linux` VMs, GPU-passthrough AI/inference VMs (`ComfyUI`), and Windows/Linux dev guests.

## Concrete Relevance to `developing-today/code`

- **Homelab Hypervisor Option**: Evaluate **[`XCP-ng 8.3 LTS` + `XOSTOR`/`LINSTOR` + AMD GPU passthrough vs. bare-metal `Talos` for the Threadripper cluster](xcp-ng-83-lts-xostor-linstor-and-amd-gpu-passthrough-for-homelab.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `XCP-ng 8.3 LTS` Aug 18, 2026 & Oct 5, 2026 updates (Live Leaf Coalesce for `QCOW2`, `20,000` VDI EXT SR scan `3m 20s` -> `20s`, `image-format` live migration, `2–2.5x` storage migration speedup, automatic `LINSTOR` DB backups on pool master + `DRBD` volume, Windows Guest Tools `9.2.385`, XAPI AMD GPU passthrough option, Rolling Pool Update warning, `XO Lite 0.25.0`), `Xen Orchestra 6.0` (Dec 2025), and `XCP-ng 9.0 Alpha` (Dec 2026) are verified directly from `xcp-ng.org/blog` and `xen-orchestra.com/blog`.

## Primary Citations

- [XCP-ng Official Blog — August 2026 Updates #1 for `8.3 LTS` (Live Leaf Coalesce, `10x` Faster SR Scans, Rolling Pool Update Warning, Aug 18, 2026)](https://xcp-ng.org/blog/2026/08/18/august-2026-updates-1-for-xcp-ng-8-3-lts/)
- [XCP-ng Official Blog — October 2026 Updates #1 for `8.3 LTS` (`LINSTOR` DB Auto-Backups, AMD GPU Passthrough, `XO Lite 0.25`, `9.0 Alpha` Sidebar, Oct 5, 2026)](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/)
- [Xen Orchestra Official Blog — `Xen Orchestra 6.0` & `XOSTOR` (Dec 18, 2025)](https://xen-orchestra.com/blog/xen-orchestra-6-0/)
