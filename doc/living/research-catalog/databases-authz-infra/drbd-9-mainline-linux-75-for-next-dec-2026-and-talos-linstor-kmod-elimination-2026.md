# DRBD 9 Mainline Revival in Linux 7.5 (`block` `for-next`, Dec 2026), DRBD 9.3.5 Variable Bitmaps, and Talos/LINSTOR Out-of-Tree Kmod Elimination

- **Catalog Lane:** Databases, AuthZ & Infra (`lane4-b071`)
- **Status:** Living research reference (late-December 2026 audit)
- **Tracking:** `Refs #20785`
- **Scope:** Mainline Linux 7.5 `for-next` DRBD 9 merge (`+61,956` / `-14,956` lines, Dec 14, 2026), out-of-tree DRBD `9.3.5` / `9.2.21` and LINSTOR `1.35.3` / Dec 2026 updates, module-transition hazards, and concrete impact on Talos Linux, NixOS, Piraeus/LINSTOR, and XCP-ng/XOSTOR homelab and `fleet` storage clusters.

## Executive Summary

On **December 14, 2026**, roughly **15 years of out-of-tree DRBD 9 development** landed in Linux block maintainer Jens Axboe's `for-next` tree, queued for the **Linux 7.5** merge window ([Phoronix](https://www.phoronix.com/news/Linux-7.5-DRBD), [SoftwareDevelopment.hu](https://softwaredevelopment.hu/articles/linux-7-5-drbd-revived/)). Since DRBD originally entered mainline in Linux `2.6.33` (2009), the in-tree kernel driver had remained stuck on the legacy **`8.4.11`** generation while LINBIT built DRBD 9 externally ([LINBIT Mainline Blog](https://linbit.com/blog/working-to-put-drbd-9-in-the-mainline-linux-kernel/)).

Three key implications stand out for `developing-today/code` (`fleet`, Talos Linux Threadripper homelab, NixOS storage nodes, and LINSTOR/Piraeus):

1. **In-Tree DRBD 9 Scope (`+61,956` / `-14,956` lines):** Following Christoph Böhmwalder's 20-patch LKML series (March 27, 2026) and review iterations with Jens Axboe, the Linux 7.5 `for-next` overhaul brings DRBD 9.x compatibility (multi-peer replication + quorum), a TCP transport, an **abstracted transport layer** (paving the way for RDMA/alternative transports), and **DAX/PMEM metadata access** directly into mainline Linux ([Phoronix](https://www.phoronix.com/news/Linux-7.5-DRBD), [SoftwareDevelopment.hu](https://softwaredevelopment.hu/articles/linux-7-5-drbd-revived/)).
2. **Eventual Elimination of Out-of-Tree Kernel Modules on Immutable OSes:** Once distributions, NixOS, and Talos Linux adopt Linux `7.5+` kernels, LINSTOR/Piraeus clusters will no longer depend on fragile out-of-tree DKMS builds, `drbd-module-loader` containers, or kernel-pinned Talos system extensions just to get DRBD 9 support—and mainline DRBD benefits from upstream kernel CI, exotic CPU testing, and maintainer review ([LINBIT Mainline Blog](https://linbit.com/blog/working-to-put-drbd-9-in-the-mainline-linux-kernel/)).
3. **Transition & Production Track Today (DRBD `9.3.5` + LINSTOR Dec 2026):** Linux 7.5 is still queued in `for-next` (not yet a stable release). Today's production track remains out-of-tree **DRBD `9.3.5` / `9.2.21`** (Nov 11, 2026) with `9.3`'s **resync without replication** and **variable bitmap block sizes (`4 KiB`–`1 MiB`)** ([LINBIT Community](https://forums.linbit.com/t/drbd-9-3-0/1078)) paired with **LINSTOR `1.35.3`** (Nov 11, 2026) and the **December 15, 2026** `linstor-server` release adding new Prometheus metrics ([LINBIT/linstor-server Releases](https://github.com/LINBIT/linstor-server/releases)). During the eventual cutover to Linux 7.5, hosts **must not mix in-tree and out-of-tree DRBD kernel modules**.

## Track Comparison: Mainline Linux 7.5 vs. Out-of-Tree DRBD `9.3.5`

| Dimension                                 | Legacy Mainline (`8.4.11`)              | Upcoming Mainline (`Linux 7.5` `for-next`, Dec 2026)                                                      | Current Production Out-of-Tree (`DRBD 9.3.5` / `9.2.21`)                                                                                          |
| :---------------------------------------- | :-------------------------------------- | :-------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Upstream Status**                       | Frozen since Linux `2.6.33` era         | Queued in Jens Axboe's `block` `for-next` (Dec 14, 2026; `+61,956` / `-14,956` LOC)                       | Production GA (Nov 11, 2026); supported by LINBIT & Piraeus/LINSTOR today                                                                         |
| **Replication & Transport**               | 2-node DRBD 8 only                      | DRBD 9.x compatibility, TCP transport, abstracted transport layer, DAX/PMEM metadata                      | Full DRBD 9.3 feature set: multi-peer quorum, RDMA/TCP, resync without replication, `4 KiB`–`1 MiB` variable bitmaps                              |
| **Immutable OS / NixOS / Talos Friction** | Unusable with LINSTOR (requires DRBD 9) | **Zero out-of-tree kmod / DKMS needed** once Linux `7.5+` ships                                           | Requires Talos DRBD system extension, `drbd-module-loader`, or Nix kernel-pinned module                                                           |
| **Upgrade / Rollout Caveats**             | Deprecated for LINSTOR                  | Large merge still subject to merge-window review; **never mix in-tree + out-of-tree modules on one host** | Enabling variable bitmap block sizes (`9.2.x` → `9.3.x`) requires metadata recreation + full-sync; kernel module reload requires failover/restart |

## Deep Technical Audit

### 1. Out-of-Tree `DRBD 9.3.x` Features & Rolling Upgrade Discipline

While waiting for Linux `7.5` to stabilize and reach Talos/NixOS LTS kernels, two `DRBD 9.3` capabilities ([LINBIT Community 9.3.0](https://forums.linbit.com/t/drbd-9-3-0/1078), [9.3.4-rc.1](https://forums.linbit.com/t/drbd-9-3-4-rc-1/1267)) matter immediately for high-I/O database volumes:

- **Resync Without Replication:** Disables live application-write mirroring during bulk resync and runs multiple bitmap-clearing passes, re-enabling write mirroring only once resync nears completion—cutting resync I/O contention and wall-clock time on busy volumes.
- **Variable Bitmap Block Sizes (`4 KiB`–`1 MiB`):** Reduces DRBD's RAM/metadata footprint on multi-terabyte NVMe pools by tracking coarser out-of-sync blocks; peers with mismatched bitmap sizes can still exchange bitmaps. **Operational caveat:** enabling variable bitmap block sizes on an existing `9.2.x` volume requires **recreating metadata and running a full-sync** (online conversion without full-sync is planned for a future release).
- **Rolling Node Upgrade Order:** Upgrading the kernel module requires unloading/reloading `drbd` (or rebooting). Recommended cluster sequence: update the arbitrator/tiebreaker first, then secondary nodes, then fail over primary role and update the final node.

### 2. Block Replication Boundaries (Why DRBD 9 Is Not a Backup)

As highlighted in the December 14, 2026 architectural review ([DRBD 9 Returns to Mainline Linux](https://nasstorage.odoo.com/blog/the-power-of-nas-in-business-data-management-2/drbd-9-returns-to-mainline-linux-why-block-replication-is-not-the-same-as-backup-789)):

- **Synchronous Protocol C Mirrors Bad Writes Instantly:** Protocol C waits for peer disk commit before acknowledging—protecting against node/disk failure, **not** accidental `rm -rf`, filesystem corruption, or ransomware (which replicate in milliseconds).
- **Split-Brain & Automatic Policies:** Automatic "discard node with fewer modifications" policies are hazardous because fewer blocks changed does not mean less critical data. Always pair DRBD 9 with **3-node quorum (or witness/arbitrator)**, fencing, and off-cluster immutable backups (e.g., R2/Garage/SeaweedFS snapshots).

## Concrete Relevance to `developing-today/code`

1. **Talos Linux & Piraeus/LINSTOR Homelab (`fleet` / Threadripper cluster):** Keep production nodes on `DRBD 9.3.5` + `LINSTOR 1.35.3+` today, and track the Linux `7.5` merge window so Talos `1.16+` / NixOS can eventually drop out-of-tree DRBD kernel extensions cleanly without module conflicts.
2. **LINSTOR Observability:** Adopt the December 15, 2026 `linstor-server` Prometheus metrics release in cluster monitoring dashboards alongside quorum/resync alerts.
3. **3-Tier Storage Hygiene:** Pair DRBD 9 Protocol C replication (HA) with LINSTOR/ZFS/LVM thin snapshots (fast rollback) and off-cluster encrypted backups (logical/ransomware recovery).

## Related Research Catalog Entries

- [DRBD 9.3.5, LINSTOR Quorum, Split-Brain & NVMe-oF/TCP Benchmarks (2026)](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)
- [LINSTOR 1.35.2, DRBD 9.3.4 & Piraeus 2.11: Consistency Groups, QoS & RWX (2026)](./linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026.md)
- [Piraeus/LINSTOR 2.12, DRBD 9.3.4 & XCP-ng 8.3 XOSTOR Late-2026 Refresh](./piraeus-linstor-212-drbd-934-and-xcp-ng-83-xostor-late-2026-refresh.md)
- [Cozystack v0.31–v1.6.0 (2025–2026): CNCF Sandbox Bare-Metal Cloud, Talos, KubeVirt & LINSTOR](./cozystack-v031-to-v160-2025-2026-cncf-sandbox-bare-metal-cloud-cozypkg-talos-tenant-workers-kubevirt-and-linstor-2026.md)
- [XCP-ng 8.3 LTS & XOSTOR (2025–2026 Refresh): XO Lite, 4Kn Large-Block DRBD Panic Caveats & Talos/IncusOS Comparison](./xcp-ng-83-lts-and-xostor-2025-2026-refresh-xo-lite-4kn-largeblock-drbd-panic-caveats-and-talos-incusos-comparison-2026.md)
