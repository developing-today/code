# XCP-ng 8.3 LTS (Aug–Oct 2026 Storage & LINSTOR/XOSTOR Updates) & XCP-ng 9.0 Alpha (Dec 2026): Live Leaf Coalesce, Automatic LINSTOR DB Backups, and AlmaLinux 10 dom0 Modernization

- **Catalog Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Batch / Series**: `lane4-b073` (`research-library-lane4-b073-v1`)
- **Last Verified**: 2026-12-24
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [XCP-ng 8.3 is now LTS (Jun 16, 2025 — XOSTOR official support & upgrade ISO)](https://xcp-ng.org/blog/2025/06/16/xcp-ng-8-3-is-now-lts/)
  - [August 2026 Updates #1 for XCP-ng 8.3 LTS (Aug 18, 2026 — Live Leaf Coalesce, SR Scan, `image-format` migration)](https://xcp-ng.org/blog/2026/08/18/august-2026-updates-1-for-xcp-ng-8-3-lts/)
  - [August 2026 Updates #2 for XCP-ng 8.3 LTS (Aug 27, 2026 — CBT leaf-coalesce, LVM metadata, sparse QCOW2 migration, VDI tags)](https://xcp-ng.org/blog/2026/08/27/august-2026-updates-2-for-xcp-ng-8-3-lts/)
  - [October 2026 Updates #1 for XCP-ng 8.3 LTS (Oct 5, 2026 — 2–2.5× storage migration, LINSTOR DB backups, OpenSSL 3.5.5, NVMe namespaces, XO Lite 0.25.0)](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/)
  - [XCP-ng 9.0 Alpha Release Notes (Dec 18, 2026 — AlmaLinux 10 dom0, Xen 4.21.2, Linux 6.12, QEMU 10.1, OVS 3.4)](https://docs.xcp-ng.org/releases/release-9-0/)

## Executive Summary

Between **August and December 2026**, the XCP-ng project delivered two distinct milestones that reshape its operational profile for homelab and bare-metal clusters running **LINSTOR/XOSTOR + DRBD** alongside Kubernetes/Talos workloads:

1. **XCP-ng `8.3` LTS Storage & LINSTOR Hardening (Aug–Oct 2026)**: Introduced **QCOW2 live leaf coalesce** (eliminating temporary snapshot reservations and heavy-write `"bump in size"` coalesce failures), cut file-based QCOW2 SR scans by **10×** (20,000 empty VDIs on EXT/NVMe dropped from **3 min 20 s → 20 s**), accelerated live storage migration by **2–2.5×** (including sparse QCOW2 zero-sector skipping and `image-format:<VDI-UUID>=<qcow2|vhd|raw>` format selection in `xe vdi-pool-migrate` / `xe vm-migrate`), added **automatic LINSTOR database backups** (stored locally on the pool master *and* on the DRBD volume holding the LINSTOR DB), upgraded dom0 OpenSSL from `3.0.9` → **`3.5.5` LTS**, stabilized multi-namespace NVMe `/dev/disk/by-id/` symlinks, and preserved VDI tags during migration for Kubernetes CSI integration.
2. **XCP-ng `9.0 Alpha` (Dec 18, 2026 — non-production preview)**: Replaces the legacy CentOS-derived dom0 with **AlmaLinux 10**, jumping to **Xen `4.21.2`**, **Linux kernel `6.12`** (derived from Oracle UEK 8 6.12 LTS + XenServer/XCP-ng dom0 patches), **XAPI `26.19`**, **QEMU `10.1`** (from `4.2.1` in `8.3`), **Open vSwitch `3.4`** (from `2.17`), and **2026 EDK2 UEFI** firmware (from 2022).

For our Threadripper homelab and `Fleet` infrastructure evaluations—complementing [Piraeus/LINSTOR 2.12 + XCP-ng 8.3 XOSTOR](./piraeus-linstor-212-drbd-934-and-xcp-ng-83-xostor-late-2026-refresh.md), [IncusOS vs. Talos vs. XCP-ng](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md), and [KubeVirt v1.10 on Talos + LINSTOR](./kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md)—**`8.3` LTS** remains the production hypervisor baseline while **`9.0 Alpha`** previews the modern kernel/QEMU/OVS foundation needed for long-term hardware and DRBD convergence.

## 1. XCP-ng `8.3` LTS Aug–Oct 2026 Storage & LINSTOR/XOSTOR Deep Dive

| Update Batch | Key Technical Changes (Verified Primary Sources) | Operational Impact & Failure Modes Mitigated |
| --- | --- | --- |
| **Aug 18, 2026 (`Updates #1`)** | **Live leaf coalesce for QCOW2**; **10× faster QCOW2 SR scan** (20k VDIs on EXT/NVMe: `3m 20s` → `20s`); `xe vdi-pool-migrate` / `xe vm-migrate` gain `image-format:<VDI-UUID>=<qcow2\|vhd\|raw>`; faster LINSTOR SR ops; defense-in-depth fix for `CVE-2026-64600` (RefluXFS on optional XFS SRs). | Removes the temporary-snapshot workaround during active-disk coalescing, reducing block-SR space reservation and preventing heavy-write `"bump in size"` coalesce failures; enables live VHD → QCOW2/RAW migrations from CLI. |
| **Aug 27, 2026 (`Updates #2`)** | Fixed **CBT + QCOW2 leaf-coalesce** failure (`tapdisk` opening `cbtlog` instead of primary QCOW2, causing `ENOTSUPP` and chain bloat); fixed **secondary-host LVM metadata corruption** during QCOW2 coalesce on block-based shared SRs; skipped empty sectors during sparse QCOW2 migration; **preserved VDI tags** on migration. | Prevents silent chain growth under backup CBT and eliminates a dangerous shared-LVM corruption mode; preserving VDI tags unblocks Kubernetes CSI volume tracking across live storage migrations. |
| **Oct 5, 2026 (`Updates #1`)** | **2–2.5× faster live storage migration** (vendor/forum measurements); **automatic LINSTOR database backups** (regularly + after every major op, saved on pool master + DRBD DB volume); fixed LINSTOR SR creation when a VG is missing on one host, RAW volume creation, and explicit missing-resource errors; **OpenSSL `3.0.9` → `3.5.5` LTS**; multi-namespace NVMe symlinks (`nvme-<model>_<serial>_<namespace>`); **XO Lite `0.25.0`** (network/bond creation, PIF rescan, VDI view); Windows Guest Tools `9.2.385` (fixes in-memory snapshot data corruption; adds `xe vif-configure-ipv4/ipv6`). | Directly addresses the #1 operational risk in hyperconverged XOSTOR/LINSTOR clusters (LINSTOR DB corruption recovery) and stabilizes NVMe passthrough/SR device naming on multi-namespace enterprise NVMe drives. |

### Critical Upgrade & Operational Guardrails (`8.3` LTS + LINSTOR)

1. **Strict Rolling Pool Update Discipline**: Updating all hosts first and rebooting them afterward causes VMs to refuse live migration due to software/local-state mismatch. Follow the documented **pool-master-first rolling sequence** (*Disable → Evacuate → Update → Reboot → Next Host*); if trapped mid-update, `xe-toolstack-restart` on each host restores migration capability.
2. **LINSTOR Version Lockstep**: LINSTOR requires all hosts in a XOSTOR pool to run matching LINSTOR versions across upgrades (which is why XCP-ng shipped a dedicated `8.2` → `8.3` XOSTOR upgrade ISO in June 2025). Never mix manual host-by-host LINSTOR package bumps without following XCP-ng's LINSTOR manual-update steps.
3. **Automation Breaking Changes (Oct 2026)**:
   - AlmaLinux 8/9/10 templates were replaced by upstream XenServer templates—display names stay identical, but **UUIDs and reference labels changed** (`almalinux-8` → `alma-8`), and new AlmaLinux 8/9 VMs now default to **UEFI** instead of BIOS.
   - On multi-namespace NVMe drives, `/dev/disk/by-id/nvme-<model>_<serial>` now deterministically points to namespace 1; update disk-passthrough or SR scripts to reference `nvme-<model>_<serial>_<namespace>`.

## 2. XCP-ng `9.0 Alpha` (Dec 18, 2026): Architectural Leap vs. `8.3` LTS

Per the [XCP-ng 9.0 Alpha documentation](https://docs.xcp-ng.org/releases/release-9-0/) (**not supported in production**):

| Subsystem | XCP-ng `8.3` LTS (Production) | XCP-ng `9.0 Alpha` (Dec 18, 2026) | Why It Matters |
| --- | --- | --- | --- |
| **dom0 OS Base** | Legacy CentOS-derived userland | **AlmaLinux 10** | Modern glibc, systemd, toolchain, and 10-year EL10 lifecycle alignment. |
| **Hypervisor (Xen)** | Xen `4.17` series | **Xen `4.21.2` + patches** | Modern CPU/IOMMU/hardware enablement for newer AMD Threadripper / EPYC platforms. |
| **dom0 Kernel** | Older 4.19 LTS lineage | **Linux `6.12`** (Oracle UEK 8 + XenServer/XCP-ng patches) | Massive leap in NVMe, NIC, and storage-stack maturity; brings dom0 closer to the [DRBD 9 mainline Linux trajectory](./drbd-9-mainline-linux-75-for-next-dec-2026-and-talos-linstor-kmod-elimination-2026.md). |
| **Control Plane (XAPI)** | `26.1.x` (in Aug 2026 updates) | **`26.19`** | Next-generation XAPI storage/network control plane. |
| **Device Model (QEMU)** | **`4.2.1`** | **`10.1`** | Jumps ~6 years of QEMU device-emulation, security, and performance improvements. |
| **Virtual Switching (OVS)** | **`2.17`** | **`3.4`** | Modern Open vSwitch datapath, tunneling, and security fixes. |
| **VM UEFI Firmware** | EDK2 (`2022`) | **EDK2 (`2026`)** | Current Secure Boot / UEFI guest compatibility. |

## 3. Concrete Relevance to Our Stack (`Fleet`, Threadripper Homelab, LINSTOR/DRBD)

1. **Homelab Hypervisor Strategy**: Keep any production/lab XCP-ng pools on **`8.3` LTS (Oct 2026+ patch level)** to capture live leaf coalesce, automatic LINSTOR DB backups, and OpenSSL `3.5.5`, while tracking **`9.0 Alpha`** strictly on disposable test nodes until `9.0` GA/LTS validates XOSTOR/LINSTOR and [DRBD 9.3.5 quorum/NVMe-oF tuning](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md).
2. **VHD → QCOW2 Live Conversion**: Where legacy VHD chains exist on XCP-ng `8.3`, test `xe vdi-pool-migrate ... image-format:<VDI-UUID>=qcow2` to move onto QCOW2 and unlock live leaf coalesce + sparse-sector migration without cold downtime.
3. **Kubernetes / Talos VM Guests on XCP-ng**: The Aug 27, 2026 VDI-tag preservation fix plus Oct 5, 2026 `2–2.5×` storage migration directly improve running Talos Linux / Kubernetes worker VMs backed by XCP-ng CSI/LINSTOR SRs—narrowing the operational gap with [KubeVirt on Talos](./kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md) and [IncusOS + LINSTOR](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md).
