# XCP-ng 8.3 LTS (Oct & Dec 2026 Updates): Xen 4.17.7-8 AMD Deep-Idle Fix, http-nbd-transfer & XOSTOR Hardening

- **Slug**: `xcpng-83-lts-dec-2026-xen-417-amd-idle-http-nbd-transfer-and-xostor-hardening-2026`
- **Category**: Bare-Metal Hypervisors, Xen, XOSTOR/LINSTOR & Homelab Infrastructure
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [XCP-ng 8.3 Dec 2026 AMD & XOSTOR Upgrade Checklist Starter](./xcpng-83-dec-2026-amd-and-xostor-upgrade-checklist-starter.md)
  - [XCP-ng 8.3 LTS & XOSTOR (2025–2026 Refresh): XO Lite, 4Kn/Large-Block & DRBD Caveats](./xcp-ng-83-lts-and-xostor-2025-2026-refresh-xo-lite-4kn-largeblock-drbd-panic-caveats-and-talos-incusos-comparison-2026.md)
  - [Xen Orchestra 6 to 6.10: RBAC, VMK Live Mount & Vates Hardening (2026)](./xen-orchestra-6-to-610-rbac-vmk-live-mount-and-vates-hardening-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Across **October 5** and **December 15, 2026**, **XCP-ng 8.3 LTS** shipped two major cumulative maintenance batches that directly resolve critical reliability, performance, and data-integrity hazards on **AMD** and **XOSTOR (LINSTOR/DRBD)** pools ([December 2026 Updates #1](https://xcp-ng.org/blog/2026/12/15/december-2026-updates-1-for-xcp-ng-8-3-lts/), [October 2026 Updates #1](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/), [XCP-ng 8.3 LTS Announcement](https://xcp-ng.org/blog/2025/06/16/xcp-ng-8-3-is-now-lts/)). Highlights include syncing **Xen `4.17.7-8`** (stopping unnecessary CPU cache flushes on AMD deep-idle states and fixing >64 vCPU visibility in Windows VMs), overhauling **`http-nbd-transfer`** (removing a ~1-second delay on every write and closing a rare silent data-corruption bug on ignored range reads), hardening **XOSTOR/LINSTOR database backups**, speeding up storage migrations **2–2.5x**, and shipping **Windows Guest Tools `9.2.385`** plus **XO Lite `0.28.1`**.

## 2. Key October–December 2026 Fixes & Operational Impact

| Subsystem | What Changed (Oct–Dec 2026) | Operational Impact |
| --- | --- | --- |
| **Xen `4.17.7-8` & Security** | Fixed guest-to-host DoS, privilege escalation & data leaks in Xen and dom0 disk/network drivers; **AMD hosts no longer flush CPU caches on deep idle**; Windows VMs >64 vCPUs see all vCPUs ([Dec 15, 2026 Update](https://xcp-ng.org/blog/2026/12/15/december-2026-updates-1-for-xcp-ng-8-3-lts/)) | Direct latency & throughput win for AMD Threadripper hosts; high-priority security patch |
| **`http-nbd-transfer` (XOSTOR HA/Redo)** | Parallel multi-client HTTP handling (stuck client no longer freezes pool); **removed ~1s artificial write delay**; 60s dead-client timeout; **fixed rare silent data corruption** when a server ignored a range request and returned offset 0 ([Dec 15, 2026 Update](https://xcp-ng.org/blog/2026/12/15/december-2026-updates-1-for-xcp-ng-8-3-lts/)) | Eliminates pool-wide HA statefile/redo-log stalls and protects against silent offset-0 corruption |
| **Storage Manager (`sm`) & XOSTOR** | Fixed periodic SR health check stopping (which also broke iSCSI re-login & XOSTOR DB backups); LINSTOR DB backups centralized in `/var/lib/linstor.d/db-backups` with per-op retention; added **"reset on boot" disks**; fixed post-crash `MAP_DUPLICATE_KEY` & snapshot-rollback paused disks; **2–2.5x faster storage migration** & large QCOW2 speedup ([Oct 5](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/), [Dec 15](https://xcp-ng.org/blog/2026/12/15/december-2026-updates-1-for-xcp-ng-8-3-lts/)) | Prevents backup disk-fill incidents and makes XOSTOR crash/snapshot recovery deterministic |
| **XAPI, Guest Tools & XO Lite** | XAPI option for **AMD GPU passthrough** quirks; HA no longer tries to start snapshots/templates; Windows Guest Tools **`9.2.385`** (fixes in-memory snapshot/backup corruption + host-driven `xe vif-configure-ipv4/6`); **XO Lite `0.25.0` → `0.28.1`** (network/bond creation, VDI side panel) ([Oct 5](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/), [Dec 15](https://xcp-ng.org/blog/2026/12/15/december-2026-updates-1-for-xcp-ng-8-3-lts/)) | Safer Windows VM backups and less dependency on full Xen Orchestra for emergency pool networking |

## 3. Trade-Offs & Failure Modes

- **Host Reboots & Template UUID Drift**: Both the October and December 2026 batches require host reboots, and the October update replaced AlmaLinux 8/9/10 templates with XenServer-provided ones whose **UUIDs and reference labels changed** (`almalinux-8` → `alma-8`, defaulting to UEFI)—breaking Terraform/Packer automation keyed on old UUIDs ([Oct 5 Update](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/)).
- **XOSTOR Version Lockstep**: Because LINSTOR requires uniform package versions across pool hosts during upgrades, operators must upgrade XOSTOR pools cleanly in sequence and verify `/var/lib/linstor.d/db-backups` hygiene ([XCP-ng 8.3 LTS](https://xcp-ng.org/blog/2025/06/16/xcp-ng-8-3-is-now-lts/), [Dec 15 Update](https://xcp-ng.org/blog/2026/12/15/december-2026-updates-1-for-xcp-ng-8-3-lts/)).

## 4. Concrete Relevance to `developing-today/code` (Threadripper Homelab)

- **AMD Threadripper Performance & GPU Passthrough**: The December 2026 Xen `4.17.7-8` deep-idle cache-flush fix plus October's XAPI AMD GPU passthrough option directly address two historical pain points for AMD Threadripper XCP-ng hosts.
- **Mandatory Patch Floor Before Running XOSTOR**: Any XCP-ng 8.3 pool using XOSTOR/LINSTOR should treat the **December 15, 2026** batch as a hard minimum to pick up the `http-nbd-transfer` silent-corruption fix and 1-second write-latency removal.

## 5. Verification & Epistemic Notes

- **Verified Facts**: XCP-ng 8.3 LTS date (Jun 16, 2025), October 5, 2026 batch (2–2.5x storage migration, large QCOW2, Windows Guest Tools `9.2.385` corruption fix, XAPI AMD GPU passthrough option, AlmaLinux template UUID/label change to `alma-8`/UEFI, XO Lite `0.25.0`), and December 15, 2026 batch (Xen `4.17.7-8` AMD deep-idle cache fix, >64 vCPU Windows fix, `sm` health-check & `/var/lib/linstor.d/db-backups` retention, "reset on boot" XOSTOR disks, `http-nbd-transfer` parallel clients + 1s write-delay removal + 60s timeout + silent offset-0 range-read corruption fix, XO Lite `0.28.1`) are verified directly from `xcp-ng.org/blog`.
