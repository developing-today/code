---
slug: xcp-ng-83-lts-and-xostor-linstor-drbd-2026-live-leaf-coalesce-auto-db-backups-and-xo-lite-2026
title: "XCP-ng 8.3 LTS & XOSTOR (LINSTOR + DRBD, Jun 2025 – Oct 2026): Live Leaf Coalesce, 2–2.5x Faster Live Storage Migration, Auto LINSTOR DB Backups & XO Lite 0.25"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - xcp-ng-83-lts-xostor-linstor-drbd-layout-for-threadripper-homelab.md
---

# `XCP-ng 8.3 LTS` & `XOSTOR` (`LINSTOR` + `DRBD`, Jun 2025 – Oct 2026): Live Leaf Coalesce, `2–2.5x` Faster Live Storage Migration, Auto `LINSTOR` DB Backups & `XO Lite 0.25`

## Summary

**`XCP-ng 8.3`** achieved official **LTS** status alongside validated **`XOSTOR`** (hyperconverged storage powered by **LINBIT `LINSTOR` + `DRBD`**) on **June 16, 2025** (`8.2` reached EOL Sep 16, 2025). Through its **August and October 2026 LTS updates**, XCP-ng shipped **QCOW2 Live Leaf Coalesce** (eliminating blocking snapshot-coalesce stalls), **10x faster QCOW2 SR scans** (`3m 20s` -> `20s` for `20,000` VDIs on NVMe), **`2–2.5x` faster live storage migrations**, **automatic `LINSTOR` database backups** stored on both the pool master and the `DRBD` volume after every major operation, XAPI live target-format conversion (`qcow2`/`vhd`/`raw`), and **`XO Lite 0.25.0`** built-in host management.

## Architecture & Evolution

- **`XOSTOR` (`LINBIT` `LINSTOR` + `DRBD`) Hyperconverged Storage**:
  - Replicates block storage across XCP-ng pool hosts via `DRBD` orchestrated by `LINSTOR`, eliminating single-point-of-failure SAN hardware in 3-node homelab/SMB clusters.
  - **Oct 2026 Hardening**: Automatic `LINSTOR` DB backups run regularly and after every major storage operation (saved both locally on the pool master and on the `DRBD` volume), alongside fixes for RAW volume creation, missing-VG SR creation, and readable missing-resource errors.
- **Storage Engine & Control-Plane Gains (Aug–Oct 2026)**:
  - **Live Leaf Coalesce (`Aug 2026`)**: Merges deleted QCOW2 snapshot chains live without blocking VM I/O or creating temporary snapshots—preventing "bump in size" write-heavy coalesce failures and lowering block-SR space reservation.
  - **10x Faster QCOW2 SR Scans (`Aug 2026`)**: `20,000` empty VDIs on NVMe EXT SR dropped from `3 min 20 s` to `20 s`.
  - **`2–2.5x` Faster Live Storage Migration & Target Format Selection (`Aug–Oct 2026`)**: `xe vm-migrate` / `xe vdi-pool-migrate` now supports `image-format:<VDI-UUID>=qcow2|vhd|raw` on the fly, and host-side guest IP config (`xe vif-configure-ipv4|ipv6`) + Windows Guest Tools `9.2.385` fixed an in-memory snapshot corruption bug.
  - **`XO Lite 0.25.0` (`Oct 2026`)**: Embedded per-host web UI can now create bonded/internal networks, rescan PIFs, and manage VDIs directly without external Xen Orchestra.

## Design Trade-Offs & Failure Modes

- **Strict Rolling Pool Update Ordering**: Updating all hosts before rebooting breaks live VM migration due to toolstack version skew—always use **Rolling Pool Update** (pool master first: disable -> evacuate -> update -> reboot -> next host), and follow `LINSTOR`'s strict version-parity requirement across pool hosts during upgrades!
- **Template UUID & Viridian Changes (`Oct 2026`)**: AlmaLinux template references renamed (`almalinux-8` -> `alma-8`, UEFI default) and `"Other install media"` disabled Viridian by default (Windows VMs must use Windows templates).

## Cross-Platform, Wasm & Android Implications

- Bare-metal Xen Type-1 hypervisor for `x86_64` Threadripper nodes—cleanly hosts `Talos Linux` Kubernetes VMs, `ComfyUI` GPU-passthrough VMs, and `NixOS` build runners with browser-accessible `XO Lite` / Xen Orchestra.

## Concrete Relevance to `developing-today/code`

- **Threadripper Homelab Virtualization**: Architect **[an `XCP-ng 8.3 LTS` + `XOSTOR` (`LINSTOR`/`DRBD`) 3-node layout for Threadripper homelab](xcp-ng-83-lts-xostor-linstor-drbd-layout-for-threadripper-homelab.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `XCP-ng 8.3` LTS & `XOSTOR` official support (Jun 16, 2025; `8.2` EOL Sep 16, 2025), Aug 2026 updates (QCOW2 live leaf coalesce, `3m20s` -> `20s` scan for `20,000` VDIs, XAPI `image-format` live migration, Rolling Pool Update requirement), and Oct 2026 updates (`2–2.5x` faster storage migration, automatic `LINSTOR` DB backups on master + DRBD volume, Windows Guest Tools `9.2.385`, `XO Lite 0.25.0`) are verified from `xcp-ng.org/blog/`.

## Primary Citations

- [XCP-ng Blog — October 2026 Updates #1 for `XCP-ng 8.3 LTS` (Auto `LINSTOR` DB Backups, `2–2.5x` Migration, `XO Lite 0.25`, Oct 5, 2026)](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/)
- [XCP-ng Blog — August 2026 Updates #1 for `XCP-ng 8.3 LTS` (Live Leaf Coalesce, `10x` SR Scan, XAPI `image-format`, Aug 18, 2026)](https://xcp-ng.org/blog/2026/08/18/august-2026-updates-1-for-xcp-ng-8-3-lts/)
- [XCP-ng Blog — `XCP-ng 8.3` Is Now LTS & Official `XOSTOR` (`LINSTOR`) Support (Jun 16, 2025)](https://xcp-ng.org/blog/2025/06/16/xcp-ng-8-3-is-now-lts/)
