# XCP-ng `8.3 LTS` (Aug–Dec 2026 Refresh): Live Leaf Coalesce, LINSTOR Auto-Backups, XO Lite `0.27` & Security Advisories

- **Slug**: `xcp-ng-83-lts-live-leaf-coalesce-qcow2-linstor-and-xapi-2026-refresh`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b063`
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Starter: XCP-ng 8.3 Live Leaf Coalesce & LINSTOR Rolling Pool Update Runbook for Homelab](./xcp-ng-83-live-leaf-coalesce-and-linstor-rpu-runbook-for-homelab-starter.md)
  - [XCP-ng 8.3 LTS & XOSTOR (2025–2026 Refresh): XO Lite, 4Kn Largeblock & Talos/IncusOS Comparison](./xcp-ng-83-lts-and-xostor-2025-2026-refresh-xo-lite-4kn-largeblock-drbd-panic-caveats-and-talos-incusos-comparison-2026.md)
  - [IncusOS with LINSTOR vs. Talos Linux & XCP-ng for Threadripper Homelab (2026)](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)

## Executive Summary

Between August and December 2026, Vates shipped a dense wave of storage, LINSTOR/XOSTOR, XAPI, and security updates for **XCP-ng `8.3 LTS`** (culminating in December 2026 Updates #1 and the first **XCP-ng `9.0 Alpha`** preview in late December 2026):

1. **QCOW2 Live Leaf Coalesce & 10x Faster SR Scans (Aug 18, 2026)**: XCP-ng `8.3 LTS` introduced **live leaf coalesce for QCOW2**, merging snapshot chains without blocking disk I/O or creating temporary snapshots—eliminating `"bump in size"` write-burst failures and cutting space reservation on block SRs. File-based QCOW2 SR scans (EXT, XFS, NFS) sped up dramatically (20,000 empty VDIs on EXT/NVMe: **`3 min 20 s` → `20 s`**) ([Aug 2026 Updates #1](https://xcp-ng.org/blog/2026/08/18/august-2026-updates-1-for-xcp-ng-8-3-lts/)).
2. **2–2.5x Faster Live Storage Migration & Automatic LINSTOR DB Backups (Oct 5 & Nov 25, 2026)**: October updates accelerated live storage migration **2–2.5x**, added **automatic LINSTOR database backups** (saved both locally on the pool master and on the DRBD volume holding the LINSTOR DB after every major operation), and fixed missing-VG SR creation and RAW volume creation ([Oct 2026 Updates #1](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/)). November updates added **delta-based snapshot storage migrations** (halving transferred bytes/destination space), **35% faster XOSTOR SR scans** (950 VDIs: **`1 min 08 s` → `44 s`**), XAPI `26.1.23`, **XO Lite `0.27.0`** (host enable/disable/detach and toolstack restart), and **Windows Guest Tools `9.2.445`** fixing in-memory snapshot data corruption ([Nov 2026 Updates #4](https://xcp-ng.org/blog/2026/11/25/november-2026-updates-4-for-xcp-ng-8-3-lts/)).
3. **High-Severity Security Advisories (Sep–Nov 2026)**: Patched dom0 root-privilege **tapdisk** flaws (`XSA-513`, `XSA-521`/`CVE-2026-102701`), an inverted **Zenbleed** mitigation (`XSA-515`/`CVE-2026-79608`), compromised **eMudhra** intermediate CAs in `ca-certificates` (Oct 22), an **actively exploited critical Xen Orchestra vulnerability (`VSA-2026-062`, Nov 10)**, Xen PV backend DoS/escape advisories (`XSA-526`/`527`/`531`), and a critical guest memory-retention privilege-escalation bug (Nov 30) ([Sep 2026 Security #1](https://xcp-ng.org/blog/2026/09/08/september-2026-security-updates-1-for-xcp-ng-8-3-lts/), [Oct 2026 Security #2](https://xcp-ng.org/blog/2026/10/13/october-2026-security-updates-2-for-xcp-ng-8-3-lts/), [Nov 2026 Security #3](https://xcp-ng.org/blog/2026/11/10/november-2026-security-updates-3-for-xcp-ng-8-3-lts/), [Nov 2026 Security #5](https://xcp-ng.org/blog/2026/11/30/november-2026-security-updates-5-for-xcp-ng-8-3-lts/)).

## Architecture, Hardware & Control-Plane Upgrades

- **XAPI Format Conversion on Live Migration**: `xe vdi-pool-migrate` and `xe vm-migrate` now accept `image-format:<VDI-UUID>=qcow2|vhd|raw` (CLI-only initially, ahead of Xen Orchestra UI), enabling live migration from legacy VHD to QCOW2/RAW ([Aug 2026 Updates #1](https://xcp-ng.org/blog/2026/08/18/august-2026-updates-1-for-xcp-ng-8-3-lts/)).
- **Hardware & Homelab Drivers (Oct–Nov 2026)**:
  - XAPI added a dedicated VM option mitigating **AMD GPU passthrough** issues ([Oct 2026 Updates #1](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/)).
  - Updated **AMD EPYC** (Milan 7003, Genoa 9004, Bergamo/Siena 97x4/8004) microcode (`2026-10-01`), fixed **Mellanox ConnectX-4** Ethernet/RDMA device registration (`mellanox-mlnxen`), added `r8125-module-alt 9.018.00` for 2.5G Realtek NICs, and fixed a **4 GiB boundary SATA data-corruption bug** ([Nov 2026 Updates #4](https://xcp-ng.org/blog/2026/11/25/november-2026-updates-4-for-xcp-ng-8-3-lts/)).
  - Refreshed AlmaLinux 8/9/10 templates (UUIDs and labels changed, e.g., `almalinux-8` → `alma-8`, UEFI default) and added Ubuntu 26.04 (Resolute Raccoon) VM template.

## Operational Failure Modes & Mitigations

1. **Rolling Pool Update Ordering Trap**: Updating all hosts in a pool _before_ rebooting them breaks VM live migration due to toolstack/state mismatch. Always follow **pool master first: disable → evacuate → update → reboot → next host** (if caught mid-failure, run `xe-toolstack-restart` on every host) ([Aug 2026 Updates #1](https://xcp-ng.org/blog/2026/08/18/august-2026-updates-1-for-xcp-ng-8-3-lts/)).
2. **LINSTOR Pool Extra Update Steps**: Manual updates on LINSTOR-backed pools require additional steps beyond standard Rolling Pool Update; verify LINSTOR DB backups exist on both pool master and DRBD before upgrading ([Aug 2026 Updates #1](https://xcp-ng.org/blog/2026/08/18/august-2026-updates-1-for-xcp-ng-8-3-lts/), [Oct 2026 Updates #1](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/)).
3. **Internet-Exposed Xen Orchestra (`VSA-2026-062`)**: Keep Xen Orchestra strictly behind Tailscale/VPN/private VLANs and patch immediately; never expose XOA directly to the public Internet ([Nov 2026 Security #3](https://xcp-ng.org/blog/2026/11/10/november-2026-security-updates-3-for-xcp-ng-8-3-lts/)).
4. **Windows VM Snapshot Data Corruption**: Host updates do **not** update in-guest drivers; manually upgrade Windows VMs to XCP-ng Windows Guest Tools **`9.2.445`** ([Nov 2026 Updates #4](https://xcp-ng.org/blog/2026/11/25/november-2026-updates-4-for-xcp-ng-8-3-lts/)).

## Relevance to `developing-today/code` (Homelab Threadripper Cluster & `Fleet`)

- **Threadripper + LINSTOR / XOSTOR Evaluation**: Automatic LINSTOR DB backups, 35% faster XOSTOR SR scans, ConnectX-4 RDMA fixes, and AMD GPU passthrough options close several major operational gaps for running XCP-ng `8.3 LTS` as a hypervisor layer under Talos/K8s or mixed Linux/Windows homelab VMs—while `XCP-ng 9.0 Alpha` (Dec 2026) warrants tracking for next-gen Xen/kernel upgrades.
- **Automation Drift Check**: Update any Packer/Terraform/Nix scripts referencing old `almalinux-*` template labels/UUIDs to `alma-*` and UEFI defaults.

## Epistemic Classification

- **Verified Facts**: All performance benchmarks (`3 min 20 s` → `20 s`, `1 min 08 s` → `44 s`, 2–2.5x migration speedup), LINSTOR auto-backups, XO Lite `0.25.0`/`0.27.0`, XAPI `26.1.23`, Windows Guest Tools `9.2.445`, and security advisories (`XSA-513`, `XSA-515`, `XSA-521`, `VSA-2026-062`, `XSA-526`/`527`/`531`) verified directly from official `xcp-ng.org/blog/2026/` release posts.
- **Vendor Claims**: 2–2.5x storage migration speedup and 35% XOSTOR scan speedup are Vates internal benchmark figures; real-world gains depend on NVMe/10–100 GbE and VDI count.
- **Speculation / Open Questions**: Release timeline and kernel/Xen version matrix for `XCP-ng 9.0` GA (Alpha announced Dec 2026).

## Primary Citations

- [August 2026 Updates #1 for XCP-ng 8.3 LTS — XCP-ng Blog](https://xcp-ng.org/blog/2026/08/18/august-2026-updates-1-for-xcp-ng-8-3-lts/)
- [September 2026 Security Updates #1 (`XSA-513`) — XCP-ng Blog](https://xcp-ng.org/blog/2026/09/08/september-2026-security-updates-1-for-xcp-ng-8-3-lts/)
- [October 2026 Updates #1 (LINSTOR Auto-Backups, 2.5x Migration, XO Lite `0.25`) — XCP-ng Blog](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/)
- [October 2026 Security Updates #2 (`XSA-515`, `XSA-521`) — XCP-ng Blog](https://xcp-ng.org/blog/2026/10/13/october-2026-security-updates-2-for-xcp-ng-8-3-lts/)
- [October 2026 Security Updates #3 (eMudhra CA Removal) — XCP-ng Blog](https://xcp-ng.org/blog/2026/10/22/october-2026-security-updates-3-for-xcp-ng-8-3-lts/)
- [November 2026 Security Updates #3 (`VSA-2026-062`, `XSA-526`/`527`/`531`) — XCP-ng Blog](https://xcp-ng.org/blog/2026/11/10/november-2026-security-updates-3-for-xcp-ng-8-3-lts/)
- [November 2026 Updates #4 (Delta Migration, XOSTOR 35% Faster, XO Lite `0.27`, Guest Tools `9.2.445`) — XCP-ng Blog](https://xcp-ng.org/blog/2026/11/25/november-2026-updates-4-for-xcp-ng-8-3-lts/)
- [November 2026 Security Updates #5 (Guest Memory Retention) — XCP-ng Blog](https://xcp-ng.org/blog/2026/11/30/november-2026-security-updates-5-for-xcp-ng-8-3-lts/)
