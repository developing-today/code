# Longhorn v1.8–v1.13.1 (2025–2026): CNCF Block Storage, SPDK V2 Data Engine, Interrupt Mode & Talos Linux

- **Slug**: `longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2`
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related Catalog Items**:
  - [Longhorn v1.13 SPDK Interrupt Mode vs LINSTOR/DRBD and Mayastor on Talos (Starter)](./longhorn-v113-spdk-interrupt-mode-vs-linstor-drbd-and-mayastor-on-talos-starter.md)
  - [OpenEBS Mayastor SPDK NVMe-oF on Talos Linux vs LINSTOR/DRBD](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md)
  - [CloudNativePG 1.30 with pgvector and LINSTOR on Talos Homelab](./cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md)

## 1. Architecture & Dual Data Engines (`V1` vs `V2 SPDK`)

Longhorn is a **CNCF Incubating** (Apache-2.0) cloud-native distributed block storage system for Kubernetes that orchestrates a dedicated storage controller and per-volume replicas using Kubernetes primitives, complete with an integrated Web UI, incremental snapshots, and change-block S3/NFSv4 backups ([Longhorn GitHub](https://github.com/longhorn/longhorn)). By `v1.13.0` (released September 29, 2026; requiring **Kubernetes >= v1.34** and a documented minimum of 3 nodes, 4 vCPU, 4 GiB RAM, and 10 Gb/s networking), Longhorn operates two distinct data planes ([Longhorn 1.13 Install Docs](https://longhorn.io/docs/1.13.0/deploy/install/), [vSAN Alternatives Comparison, Oct 2026](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/)):

- **V1 Data Engine (Legacy / Default)**: Microservice engine exposing volumes via host **`open-iscsi`** (`iscsid`/`iscsiadm`) and storing replica extents on host `ext4` or `XFS` filesystems. Mature features include IPv6 dual-stack (`v1.11`), `ReadWriteOncePod` (`v1.11`), RWX via NFSv4 Share Manager HA (`v1.12`), recurring system backups, bit-rot checksum verification, and age-based backup retention (`v1.13`) ([Longhorn Release History](https://github.com/longhorn/longhorn/wiki/Release-History)).
- **V2 Data Engine (`longhorn-spdk-engine`, GA in `v1.12`/`v1.13`)**: User-space **SPDK** engine speaking NVMe-oF/TCP (plus **UBLK frontend** added in `v1.9`) directly over raw block-type disks (`vfio_pci`, `uio_pci_generic`, `nvme-tcp`) ([longhorn-spdk-engine](https://github.com/longhorn/longhorn-spdk-engine), [Longhorn 1.13 Install Docs](https://longhorn.io/docs/1.13.0/deploy/install/)).
  - **Full Interrupt Mode (`v1.13`)**: Replaces pure 100% CPU busy-polling with interrupt-driven I/O to cut idle core burn—addressing the biggest homelab objection to SPDK engines like Mayastor ([Longhorn v1.13.0 Summary](https://blog.bierochs.org/blog/update-helm-release-longhorn-to-v1-13-0/), [r/kubernetes Storage Discussion](https://www.reddit.com/r/kubernetes/comments/1sl7eao/kubernetes_storage/)).
  - **Dedicated SPDK Admin Reactor Core (`v1.13.1`)**: Reserves the first core of `data-engine-cpu-mask` strictly for the admin reactor while remaining cores run NVMe-oF/UBLK I/O pollers, preventing heavy I/O from starving RPCs (minimum **2 CPU cores** recommended for V2 stability), and bumps default `data-engine-iobuf-large-pool-size` from `1024` to `6144` ([Longhorn v1.13.1 Releases](https://github.com/longhorn/longhorn/releases)).

## 2. Talos Linux Requirements & Operational Constraints

Longhorn officially supports Talos Linux (`v1.6`+ for V1, `v1.8`+ for V2), but Talos's immutable image omits host iSCSI binaries and `nsenter`, requiring explicit Image Factory extensions and kernel configuration ([Longhorn on Talos Guide, 2026](https://oneuptime.com/blog/post/2026-03-03-set-up-longhorn-storage-on-talos-linux/view), [Longhorn 1.13 Install Docs](https://longhorn.io/docs/1.13.0/deploy/install/)):

- **V1 on Talos**: Bake **`siderolabs/iscsi-tools`** (`iscsiadm` + `iscsi_tcp` module) and **`siderolabs/util-linux-tools`** (`nsenter`) into the Talos installer image; add NFSv4 client support for RWX volumes.
- **V2 SPDK on Talos**: Requires **Linux kernel >= 6.7**, `vfio_pci`, `uio_pci_generic`, and `nvme-tcp` modules, **2 GiB of 2 MiB HugePages** per node, SSE4.2 (AMD64) or ARM64 CPUs, and raw block disks whose **entire IOMMU group** can be claimed by `vfio-pci` (if a motherboard shares an IOMMU group across multiple NVMe/PCIe devices, VFIO must bind all of them).

## 3. Critical 2026 Failure Modes & Upgrade Hazard (`v1.13.0` vs `v1.13.1`)

Longhorn's `v1.13.1` release notes document severe real-world failure modes in early `v1.13.0` V2 deployments that operators must account for ([Longhorn v1.13.1 Releases](https://github.com/longhorn/longhorn/releases)):

- **Unsupported Live Upgrade to `v1.13.0`**: Live upgrading the V2 Data Engine from `v1.12.2` to `v1.13.0` is **explicitly unsupported**—`v1.13.0` deleted user-created V2 snapshots during live upgrade (`#14582`) and risked crashing `spdk_tgt`. Operators must upgrade directly to **`v1.13.1+`** (or detach all V2 volumes first).
- **Blast Radius of `spdk_tgt` Crashes**: Each `spdk_tgt` crash restarts **every V2 replica and engine on the node**. `v1.13.1` patched five crash bugs: NVMe-oF unmap double-free (`#14482`), `bdev_channel_destroy_resource` assertion (`#14411`), `blob_insert_cluster_msg` snapshot/write race (`#14353`), concurrent expose transports (`#14399`), and large block reads in interrupt mode (`#14095`).
- **Rebuild Deadlocks & Snapshot Purge Hazard**: `v1.13.1` resolved three V2 rebuild/snapshot deadlocks (`#14589`, `#14619`, `#14596`), yet upstream still warns **not to restart V2 `instance-manager` pods or reboot nodes while snapshots are being deleted or purged** (`#14474`), as doing so can cause V2 data corruption or `lvstore` load failures.
- **Volume Group Snapshot Caveat**: `v1.13` Volume Group Snapshots snapshot each member volume independently rather than at a single atomic point in time ([Longhorn v1.13.0 Summary](https://blog.bierochs.org/blog/update-helm-release-longhorn-to-v1-13-0/)).

## 4. Trade-offs vs. LINSTOR/DRBD 9.3 & OpenEBS Mayastor

| Attribute                       | Longhorn V1 (`v1.13.1`)                  | Longhorn V2 SPDK (`v1.13.1`)                                     | LINSTOR / DRBD `9.3`                       | OpenEBS Mayastor (`2.12`)                      |
| :------------------------------ | :--------------------------------------- | :--------------------------------------------------------------- | :----------------------------------------- | :--------------------------------------------- |
| **Data Plane**                  | Go/C + `open-iscsi` on ext4/XFS          | User-space SPDK NVMe-oF / UBLK                                   | Kernel DRBD on LVM/ZFS                     | User-space SPDK NVMe-TCP                       |
| **Idle CPU Burn**               | Low                                      | Reduced via **Full Interrupt Mode** (min 2 cores: 1 admin + I/O) | Minimal (kernel interrupt-driven)          | High (pinned polling cores, no CFS throttling) |
| **Built-in UI & S3/R2 Backups** | Yes (incremental change-block S3/NFSv4)  | Yes (same control plane; periodic backups strongly advised)      | Separate (`linstor-backup-shipping` / CLI) | External (Velero / CSI snapshots)              |
| **Talos Friction**              | Low (`iscsi-tools` + `util-linux-tools`) | Medium (HugePages + IOMMU group isolation)                       | Medium (DRBD kernel module extension)      | Medium (HugePages + `iova-mode=pa` + drain)    |
| **2-Node + Tiebreaker**         | 3-node minimum recommended               | 3-node minimum recommended                                       | Native 2 data nodes + diskless tiebreaker  | 3-node minimum recommended                     |

## 5. Cross-Platform, Edge & Homelab Implications

- **ARM64 & Mixed Clusters**: Longhorn supports AMD64 and ARM64 (`v1.13.0` still notes an ARM64 NVMe-backed block-type node disk limitation for V2).
- **S3 / Cloudflare R2 Offsite DR**: Longhorn's native S3-compatible incremental change-block backup target + Disaster Recovery (DR) standby volumes + `v1.11` backup-only encryption (without in-cluster LUKS overhead) makes Cloudflare R2 an inexpensive zero-egress offsite backup target for homelab StatefulSets.

## 6. Concrete Relevance to Our Projects (`Fleet`, Homelab Threadripper Cluster, Cloudflare R2)

- **Talos Threadripper Homelab**: For clusters running on 2 data nodes + tiebreaker or wanting kernel-level stability without VFIO IOMMU-group conflicts, **LINSTOR/DRBD 9.3** remains the safer primary block layer. However, for a 3-node Talos cluster where turnkey Web UI, native RWX NFSv4 HA, and incremental **Cloudflare R2** backups matter most, **Longhorn `v1.13.1+`** (V1 for general workloads; V2 with Full Interrupt Mode evaluated cautiously on dedicated IOMMU-isolated NVMe) is a compelling alternative.
- **Upgrade & Backup Policy**: Any Longhorn V2 testbed in `Fleet` must pin `>= v1.13.1`, allocate `>= 2` SPDK cores (`data-engine-cpu-mask`), set `data-engine-iobuf-large-pool-size: 6144`, and enable recurring R2 backups.

## 7. Primary Citations & Links

1. [longhorn/longhorn GitHub Repository](https://github.com/longhorn/longhorn)
2. [longhorn/longhorn GitHub Releases (`v1.13.1` & `v1.13.0`)](https://github.com/longhorn/longhorn/releases)
3. [Longhorn Official Release History Wiki (`v1.8`–`v1.12`)](https://github.com/longhorn/longhorn/wiki/Release-History)
4. [Longhorn v1.13.0 Quick Installation & V1/V2 Requirements](https://longhorn.io/docs/1.13.0/deploy/install/)
5. [longhorn/longhorn-spdk-engine GitHub](https://github.com/longhorn/longhorn-spdk-engine)
6. [How to Set Up Longhorn Storage on Talos Linux (OneUptime, 2026)](https://oneuptime.com/blog/post/2026-03-03-set-up-longhorn-storage-on-talos-linux/view)
7. [Longhorn v1.13.0 Release Summary (Dec 2026)](https://blog.bierochs.org/blog/update-helm-release-longhorn-to-v1-13-0/)
8. [Open Source Block Storage: vSAN Alternatives Compared (Oct 2026)](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/)
