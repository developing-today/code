# Longhorn v1.13 SPDK Interrupt Mode vs LINSTOR/DRBD 9.3 and Mayastor on Talos

- **Slug**: `longhorn-v113-spdk-interrupt-mode-vs-linstor-drbd-and-mayastor-on-talos-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (Deep Research & Homelab Evaluation Playbook)
- **Created**: `2026-12-23`
- **Last Verified**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Parent Epic**: `Refs #20785`
- **Related Articles**:
  - [Longhorn v1.8–v1.13.1 SPDK V2 Data Engine, Interrupt Mode & Talos Linux](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md)
  - [OpenEBS Mayastor SPDK NVMe-oF on Talos Linux vs LINSTOR/DRBD](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md)
  - [CloudNativePG 1.30 with pgvector and LINSTOR on Talos Homelab](./cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md)

## 1. Architecture & Decision Context

Selecting a Kubernetes CSI block storage engine for an immutable **Talos Linux** homelab (Threadripper NVMe nodes running `Fleet` control services and CloudNativePG stateful databases) hinges on four constraints: **idle CPU/wall-power burn**, **IOMMU/kernel friction on Talos**, **2-node vs. 3-node quorum behavior**, and **zero-egress offsite backup to Cloudflare R2**.

Longhorn **`v1.13.0`** (Sep 29, 2026, requiring **Kubernetes >= v1.34**; minimum documented cluster of 3 nodes, 4 vCPU, 4 GiB RAM, 10 Gb/s networking) and **`v1.13.1`** fundamentally shifted the SPDK trade-off by making the V2 Data Engine (`longhorn-spdk-engine`) **fully event-driven in Interrupt Mode**—so SPDK reactors sleep waiting for I/O events instead of burning 100% of pinned CPU cores in busy-polling loops ([Longhorn v1.13.0 SourceForge Mirror](https://sourceforge.net/projects/longhorn.mirror/files/v1.13.0/), [Longhorn v1.13.1 Releases](https://github.com/longhorn/longhorn/releases)). `v1.13.1` further isolates the first core of `data-engine-cpu-mask` as a dedicated SPDK admin reactor (minimum **2 cores** recommended: 1 admin + `>= 1` I/O) and increases `data-engine-iobuf-large-pool-size` from `1024` to `6144` ([Longhorn v1.13.1 Releases](https://github.com/longhorn/longhorn/releases)).

## 2. Three-Way Comparison on Talos Linux

| Dimension                      | Longhorn V1 (`v1.13.1`)                                                         | Longhorn V2 SPDK (`v1.13.1`, Interrupt Mode)                                                                                           | LINSTOR / DRBD `9.3`                                                 | OpenEBS Mayastor (`2.12`)                                           |
| :----------------------------- | :------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------- | :------------------------------------------------------------------ |
| **Data Plane**                 | Go/C + `open-iscsi` over host `ext4`/`XFS`                                      | User-space SPDK NVMe-oF/TCP or UBLK over raw NVMe (`vfio-pci`) or AIO                                                                  | Kernel-space DRBD over LVM-thin / ZFS                                | User-space SPDK NVMe-oF/TCP                                         |
| **Idle CPU & Power**           | Low (standard Linux I/O interrupts)                                             | Low-to-moderate (event-driven Full Interrupt Mode; min 2-core mask: 1 admin + 1 I/O)                                                   | Minimal (kernel interrupt-driven; zero pinned user-space pollers)    | High (pinned busy-polling cores; sensitive to CFS throttling)       |
| **Talos Extensions / Boot**    | `siderolabs/iscsi-tools` + `siderolabs/util-linux-tools`                        | Kernel `>= 6.7` (avoids SPDK `#3116` memory corruption), `vfio_pci`, `uio_pci_generic`, `nvme-tcp`, `2 GiB` HugePages (`1024 × 2 MiB`) | DRBD kernel module extension (`drbd`), thin-provisioning / ZFS tools | HugePages (`2 MiB`), `nvme-tcp`, `iova-mode=pa`, strict CPU pinning |
| **IOMMU Requirement**          | None                                                                            | **Strict**: NVMe must be in an isolatable IOMMU group for `vfio-pci` (else falls back to AIO)                                          | None                                                                 | Strict if binding `vfio-pci`                                        |
| **Cluster Topology**           | 3-node minimum recommended                                                      | 3-node minimum recommended                                                                                                             | **Native 2 data nodes + diskless tiebreaker**                        | 3-node minimum recommended                                          |
| **Cloudflare R2 Offsite DR**   | Native incremental change-block S3 backup + DR standby + backup-only encryption | Native incremental S3 backup (strongly advised alongside V2)                                                                           | Separate `linstor-backup-shipping` / CLI or CNPG Barman WAL archive  | External (Velero / CSI volume snapshots)                            |
| **V1+V2 Coexistence Overhead** | Default `Guaranteed Instance Manager CPU: 12%`                                  | Separate `instance-manager` pod per enabled engine on each node                                                                        | Single kernel module + lightweight satellite                         | Dedicated `io-engine` daemonset                                     |

_Sources: [Longhorn v1.13.0 Best Practices](https://longhorn.io/docs/1.13.0/best-practices/), [Longhorn v1.13.1 Releases](https://github.com/longhorn/longhorn/releases), [Companion Deep Dive](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md)._

## 3. Mechanics, IOMMU Verification & Homelab Benchmark Protocol

### A. Threadripper IOMMU Group Audit (Before Binding `vfio-pci`)

Per [Longhorn v1.13.0 Best Practices](https://longhorn.io/docs/1.13.0/best-practices/), SPDK's zero-copy user-space NVMe driver requires two hard prerequisites on Talos before adding a block-type disk:

1. **Clean Disks**: Since `v1.11.0`, Longhorn refuses block disks with any existing filesystem or partition table (`wipefs -a /dev/nvmeXn1` required).
2. **Isolatable IOMMU Groups**: If an NVMe drive shares an IOMMU group with a PCIe bridge or another device (common on chipset-attached M.2 slots vs. CPU-direct Threadripper PCIe lanes), SPDK **cannot** bind it with `vfio-pci` and must fall back to **AIO mode** (losing zero-copy NVMe polling/interrupt benefits). On Talos, inspect `/sys/kernel/iommu_groups/` via `talosctl read` / debug container before enabling V2 block disks, and reserve CPU-direct PCIe NVMe lanes for `vfio-pci` while keeping boot/OS NVMe on a separate IOMMU group.

### B. Idle Power & CPU Overhead Benchmark Matrix (To Execute on Homelab Hardware)

To settle the Threadripper homelab trade-off quantitatively without guessing, run a standardized 3-engine harness on identical NVMe media (e.g., `fio` 4K random R/W `qd=1,32` + 128K sequential + idle wall-power measurement via smart PDU/IPMI over 15 minutes):

- **Baseline 1 — LINSTOR/DRBD `9.3`**: Kernel interrupt-driven replication; measure idle watts, `p99` 4K write latency, and rebuild throughput.
- **Baseline 2 — Longhorn `v1.13.1` V2 Full Interrupt Mode**: Pin `data-engine-cpu-mask` to 2 cores (1 admin + 1 I/O), `data-engine-iobuf-large-pool-size: 6144`, kernel `>= 6.7`; compare idle watts against Mayastor's busy-polling draw and verify interrupt-mode stability under large block reads (`#14095` fix).
- **Baseline 3 — OpenEBS Mayastor**: Compare pinned-core polling idle watts and CFS-throttling sensitivity on Talos.

### C. Cloudflare R2 Incremental Backup & Restore Benchmark

Longhorn's S3-compatible backup target supports incremental change-block uploads, age-based retention (`v1.13`), and **backup-only encryption** (`v1.11+`, encrypting data at rest in R2 without paying LUKS overhead on local NVMe) ([Companion Deep Dive](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md)). Because Cloudflare R2 charges zero egress, benchmark:

1. Initial full backup upload throughput vs. incremental 10% dirty-block backup duration on a `50 GiB` PVC.
2. Cold DR restore time from R2 to a fresh PVC (confirming S3-endpoint multipart tuning and TLS overhead).
3. Note for **CloudNativePG**: Prefer CNPG's native **Barman / WAL archiving directly to R2** for Postgres PITR rather than relying solely on block-level Volume Group Snapshots (which Longhorn `v1.13` takes per-volume rather than atomically across a group).

## 4. Critical Failure Modes & Operational Guardrails

- **Never Deploy `v1.13.0` for V2 Live Upgrades**: Live-upgrading V2 from `v1.12.2` to `v1.13.0` is unsupported and deleted user V2 snapshots (`#14582`). Pin **`>= v1.13.1`**, which also patches five `spdk_tgt` crash bugs (`#14482`, `#14411`, `#14353`, `#14399`, `#14095`) and three V2 rebuild/snapshot deadlocks (`#14589`, `#14619`, `#14596`) ([Longhorn v1.13.1 Releases](https://github.com/longhorn/longhorn/releases)).
- **Node-Wide `spdk_tgt` Blast Radius**: A single `spdk_tgt` process hosts every V2 replica/engine on a node; a crash restarts all V2 volumes on that node simultaneously.
- **Snapshot Purge Reboot Hazard (`#14474`)**: Upstream explicitly warns against restarting V2 `instance-manager` pods or rebooting nodes while V2 snapshots are being deleted/purged, as it can corrupt V2 data or break `lvstore` loading.
- **Dual-Engine Resource Planning**: Enabling both V1 and V2 on the same Talos node spawns **two** `instance-manager` pods per node (each inheriting `Guaranteed Instance Manager CPU`, default `12%`) ([Longhorn v1.13.0 Best Practices](https://longhorn.io/docs/1.13.0/best-practices/)).

## 5. Cross-Platform, ARM64 & Edge Implications

- **ARM64 Caveat**: Longhorn runs on both AMD64 and ARM64, but `v1.13.0` still documents a limitation for ARM64 NVMe-backed V2 block-type node disks—keep ARM64 edge/Apple-Silicon-VM nodes on Longhorn V1 or LINSTOR/DRBD rather than V2 SPDK until upstream closes the gap.
- **Wasm / Android**: Not directly applicable to block CSI storage; however, `id` and `Fleet` stateful APIs serving Android/Wasm clients inherit tail-latency directly from PVC write `fsync` stability.

## 6. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Longhorn `v1.13.0` Full Interrupt Mode event-driven reactors (`sourceforge.net/projects/longhorn.mirror/files/v1.13.0/`), kernel `>= 6.7` SPDK `#3116` guidance, `wipefs -a` requirement since `v1.11.0`, IOMMU isolation requirement (with AIO fallback when sharing a PCIe bridge), `2 GiB` HugePages (`1024 × 2 MiB`), `12%` default Guaranteed Instance Manager CPU, and dual `instance-manager` pod behavior (`longhorn.io/docs/1.13.0/best-practices/`); `v1.13.1` dedicated admin reactor core, `iobuf-large-pool-size` bump (`1024 → 6144`), and crash/deadlock issue numbers (`github.com/longhorn/longhorn/releases`).
- **Vendor Claims**: Full Interrupt Mode's real-world idle watt reduction vs. kernel DRBD on Threadripper hardware is claimed qualitatively by upstream/community notes without standardized Threadripper wall-power numbers.
- **Speculation / Pending Homelab Measurement**: Exact idle-watt delta, `p99` `fio` latency, and Cloudflare R2 incremental backup/restore MiB/s on Drew's Threadripper Talos cluster must be measured locally using the Section 3 harness before promoting Longhorn V2 over LINSTOR/DRBD.

## 7. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`Fleet` (Talos Threadripper Homelab)**: Keep **LINSTOR/DRBD `9.3`** as the default production block layer for **2-node + tiebreaker** topologies and CloudNativePG primary storage (zero VFIO IOMMU hazards, minimal idle power, native kernel stability). Evaluate **Longhorn `v1.13.1+`** on a **3-node** Talos cluster when turnkey Web UI, native RWX NFSv4 HA, and built-in incremental **Cloudflare R2** backups outweigh V2's IOMMU/HugePages complexity.
- **`Super` & `id` Backing Stores**: Pair CloudNativePG on LINSTOR (or Longhorn V1/V2) with direct CNPG Barman WAL archiving to Cloudflare R2 rather than relying on non-atomic volume-group snapshots.
- **`Launchpad` & `Roc`**: Store static Wasm/arcade asset bundles directly in Cloudflare R2 (not replicated block PVCs), reserving block CSI storage strictly for stateful databases, queues, and build caches.

## 8. Primary Citations

- [Longhorn v1.13.0 Best Practices (V1/V2 Requirements, IOMMU, HugePages, CPU Sizing)](https://longhorn.io/docs/1.13.0/best-practices/)
- [longhorn/longhorn GitHub Releases (`v1.13.1` & `v1.13.0`)](https://github.com/longhorn/longhorn/releases)
- [Longhorn v1.13.0 Release Files & Interrupt Mode Summary (SourceForge Mirror, Sep 29, 2026)](https://sourceforge.net/projects/longhorn.mirror/files/v1.13.0/)
- [Longhorn v1.13.0 Quick Installation Docs](https://longhorn.io/docs/1.13.0/deploy/install/)
- [longhorn/longhorn-spdk-engine (GitHub)](https://github.com/longhorn/longhorn-spdk-engine)
- [How to Set Up Longhorn Storage on Talos Linux (OneUptime, 2026)](https://oneuptime.com/blog/post/2026-03-03-set-up-longhorn-storage-on-talos-linux/view)
