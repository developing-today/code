# DRBD 9.3 Variable-Granularity Out-of-Sync Bitmaps & Resync-Without-Replication Protocol

- **Slug**: `drbd93-variable-bitmap-resync-protocol`
- **Category**: `protocols-standards`
- **Lane**: `lane-4 (databases-authz-infra)`
- **Status**: `r2` (promoted deep research; expanded from `r1` starter draft)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Tracking**: `Refs #20785`
- **Related Items**:
  - [DRBD 9.3, LINBIT LINSTOR 1.33 & Kubernetes CSI 1.10+](../software-tools/drbd-93-linstor-133-csi-resync-architecture.md)
  - [Latency Ladder](../crosscutting/latency-ladder.md)

## 1. Executive Summary

Released across **`drbd-9.3.0`** (Dec 1, 2025) through **`drbd-9.3.5`** (Nov 18, 2026) alongside **`drbd-utils 9.33+`**, LINBIT's **DRBD 9.3** protocol branch (`api:genl2/proto:86-101,118-123/transport:19`, forked between `9.2.12` and `9.2.13`) overhauls two core block-replication mechanics that had remained fixed for 25 years ([DRBD 9.3.0 Release Announcement](https://forums.linbit.com/t/drbd-9-3-0/1078), [DRBD 9.0 User Guide](https://linbit.com/drbd-user-guide/drbd-guide-9_0-en/)):

1. **Variable-Granularity Out-of-Sync Bitmaps (`4 KiB`–`1 MiB`) + Standalone Zero-Bitmap Mode**: Operators can tune bitmap block size from `4 KiB` up to `1 MiB` at metadata creation time—cutting per-TiB RAM overhead from **32 MiB/TiB** down to **128 KiB/TiB** (256x)—while still replicating across peers with heterogeneous bitmap granularities during rolling migrations, or omitting bitmap allocation entirely on standalone peerless volumes ([Reducing DRBD Memory Requirements](https://linbit.com/blog/reducing-drbd-memory-requirements/), [DRBD 9.3.0 Release Announcement](https://forums.linbit.com/t/drbd-9-3-0/1078)).
2. **Resync Without Replication (Default in 9.3.x)**: During recovery of a lagging peer, DRBD 9.3 disables live application-write mirroring, sweeps dirty bitmap extents across multiple resync passes, and re-enables live mirroring only when resync is nearly complete—cutting foreground write amplification and resync time on write-heavy NVMe volumes, with an explicit config toggle to restore classic 9.2 dual-stream resync ([DRBD 9.3.0 Release Announcement](https://forums.linbit.com/t/drbd-9-3-0/1078), [DRBD 9.3.0-rc.1 Announcement](https://forums.linbit.com/t/drbd-9-2-14-rc-1-and-drbd-9-3-0-rc-1/826)).

## 2. Protocol Mechanics & State Models

### 2.1 Variable-Granularity Out-of-Sync Bitmaps

Every replicated DRBD volume maintains an in-memory and on-disk change-tracking bitmap marking extents written while a peer is disconnected. Under DRBD `<= 9.2`, each bit represented exactly `4 KiB` (`32,768 KiB` = `32 MiB` of bitmap RAM per `1 TiB` per peer). DRBD 9.3 parameterizes this from `4 KiB` to `1 MiB` ([Reducing DRBD Memory Requirements](https://linbit.com/blog/reducing-drbd-memory-requirements/)):

| Bitmap Granularity           | Bitmap RAM per 1 TiB (per Peer) | Reduction vs. 4 KiB | Primary Operational Trade-Off                                                                                                              |
| :--------------------------- | :------------------------------ | :------------------ | :----------------------------------------------------------------------------------------------------------------------------------------- |
| **`4 KiB`** (legacy default) | `32,768 KiB` (32 MiB)           | `1x`                | Minimal resync write amplification for random 4K OLTP; high RAM on multi-TiB pools                                                         |
| **`8 KiB`**                  | `16,384 KiB` (16 MiB)           | `2x`                | Balanced step-down for mixed database/VM workloads                                                                                         |
| **`16 KiB`**                 | `8,192 KiB` (8 MiB)             | `4x`                | Matches PostgreSQL/InnoDB 8K–16K page scales cleanly                                                                                       |
| **`32 KiB`**                 | `4,096 KiB` (4 MiB)             | `8x`                | Strong RAM savings for general KubeVirt / container PVCs                                                                                   |
| **`1 MiB`** (maximum)        | `128 KiB` (0.125 MiB)           | `256x`              | Tiny RAM footprint on 10–100 TiB volumes, but a single 4 KiB dirty write forces a full `1 MiB` resync extent (higher RTO after disconnect) |

- **Metadata-Creation Constraint & Rolling Migration**: Bitmap block size is fixed at **metadata creation** (changing an existing volume currently requires recreating metadata and performing a full sync; online resizing is planned for a future release). Because DRBD 9.3 supports **heterogeneous bitmap exchange** between peers with different granularities, operators can migrate a cluster one replica at a time without downtime ([DRBD 9.3.0 Release Announcement](https://forums.linbit.com/t/drbd-9-3-0/1078), [Reducing DRBD Memory Requirements](https://linbit.com/blog/reducing-drbd-memory-requirements/)).
- **Standalone Zero-Bitmap Mode**: When a DRBD resource has zero defined peers ("waiting in the wings" in single-AZ deployments), DRBD 9.3 can omit bitmap allocation entirely until a replication peer is attached ([Reducing DRBD Memory Requirements](https://linbit.com/blog/reducing-drbd-memory-requirements/)).

### 2.2 Resync Without Replication State Machine & Durability Window

In DRBD `<= 9.2`, a `SyncSource` primary simultaneously mirrored every live application write _and_ streamed background resync blocks to the `SyncTarget`—causing double write I/O on the target, queue contention, and foreground tail-latency spikes when the target disk saturated.

In DRBD `9.3.x` (default):

1. **Pass Loop (Mirroring Off)**: The primary marks incoming application writes as dirty in the out-of-sync bitmap _without_ sending live write-replication packets to the `SyncTarget`. Meanwhile, the resync cursor performs **multiple passes** over the bitmap, transferring dirty extents cleanly in sequential order ([DRBD 9.3.0 Release Announcement](https://forums.linbit.com/t/drbd-9-3-0/1078)).
2. **Convergence Cutover (Mirroring On)**: Once the remaining out-of-sync bit count drops below the convergence threshold ("nearly complete"), DRBD enables live application write mirroring and drains the residual bits to `UpToDate` ([DRBD 9.3.0 Release Announcement](https://forums.linbit.com/t/drbd-9-3-0/1078)).
3. **Durability / RPO Analysis**: In _both_ classic dual-stream resync and resync-without-replication, a `SyncTarget` is marked `Inconsistent` until the resync completes—meaning if the active `Primary` suffers total permanent loss mid-resync, the `SyncTarget` cannot be promoted cleanly without data loss anyway. However, because resync-without-replication avoids overwriting the same hot blocks repeatedly during heavy writes, it shortens the total `Inconsistent` vulnerability window (improving practical durability) while keeping foreground p99 latency isolated from the recovering peer—at the cost of slightly more total bytes transferred if the convergence pass chases an ultra-hot write working set faster than network/NVMe bandwidth.

## 3. 2025–2026 Hardening & Failure Modes (`9.3.0` → `9.3.5`)

Tracking DRBD's `9.3.x` stabilization arc from Dec 2025 through Nov 2026 reveals several subtle kernel/protocol failure modes that operators **must** patch past (`>= 9.3.5`) before production rollout ([DRBD 9.3.0-rc.5](https://forums.linbit.com/t/drbd-9-2-16-rc-1-and-drbd-9-3-0-rc-5/1062), [DRBD 9.3.5-rc.2](https://forums.linbit.com/t/drbd-9-2-21-rc-2-and-drbd-9-3-5-rc-2/1305)):

1. **Sync-Source OOM Under `rs-discard-granularity`**: Fixed in `9.3.5-rc.2` (Nov 2026) by enforcing `max-buffers` on the target and allocating resync read pages lazily at submission time.
2. **Bitmap Write-Out Receiver Deadlock & Memory Bound**: Fixed in `9.3.5-rc.2` when a link drops mid-bitmap-write at resync completion; also fixed `WFBitMapT` attach hangs and `Inconsistent`-with-0-bits-left stalls.
3. **`>10 TiB` `P_PEERS_IN_SYNC` Storm**: Fixed in `9.3.0-rc.5`/`9.3.0`, where finishing resync on huge volumes emitted excessive `P_PEERS_IN_SYNC` packets causing latency spikes.
4. **Resync Queue Backing-Device Contention**: Fixed in `9.3.5-rc.2` by bounding the resync queue at the backing device so foreground application I/O does not queue behind resync traffic.
5. **Empty-Resync vs. Live-Write Race**: Fixed in `9.3.0-rc.1` / `9.2.14-rc.1` so a write racing a very short resync cannot be missed on the target ([DRBD 9.3.0-rc.1](https://forums.linbit.com/t/drbd-9-2-14-rc-1-and-drbd-9-3-0-rc-1/826)).
6. **Kernel Module Reload Downtime**: Upgrading `9.2.x` → `9.3.x` requires unloading/reloading the out-of-tree `drbd9` kernel module (rolling node reboot/failover via arbitrator → secondary → primary switchover) ([DRBD 9.3.0 Release Announcement](https://forums.linbit.com/t/drbd-9-3-0/1078)).

## 4. Evidence Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**: DRBD `9.3.0` (Dec 1, 2025) through `9.3.5` (Nov 18, 2026) release milestones, `drbd-utils 9.33+` requirement, `4 KiB`–`1 MiB` bitmap granularity range, exact per-TiB memory table (`32,768` / `16,384` / `8,192` / `4,096 KiB`), creation-time metadata constraint, heterogeneous peer bitmap exchange, standalone zero-bitmap mode, multi-pass resync-without-replication mechanics, and `9.3.0-rc.1`–`9.3.5-rc.2` bug fixes ([DRBD 9.3.0](https://forums.linbit.com/t/drbd-9-3-0/1078), [Reducing DRBD Memory Requirements](https://linbit.com/blog/reducing-drbd-memory-requirements/), [DRBD 9.3.5-rc.2](https://forums.linbit.com/t/drbd-9-2-21-rc-2-and-drbd-9-3-5-rc-2/1305)).
- **Vendor Claims**: LINBIT reports that resync-without-replication speeds up resync completion and reduces foreground I/O load for most write-intensive workloads, and validated `9.3.0-rc.6` in internal dogfooding ([DRBD 9.3.0 Mailing List](https://lists.linbit.com/pipermail/drbd-announce/2025-December/000861.html), [LINBIT Blog](https://linbit.com/blog/exciting-new-drbd-features/)).
- **Speculation / Unmeasured Lab Benchmarks**: Exact p99 foreground write latency and total resync duration on our own NVMe Gen4/Gen5 homelab cluster comparing `9.2` vs. `9.3.5+` across `4 KiB`, `64 KiB`, and `1 MiB` granularities under sustained random-write PostgreSQL/fio loads remain unmeasured in our lab and require a dedicated homelab benchmark run.

## 5. Cross-Platform, Wasm & Android Implications

- **Linux Kernel Only**: DRBD 9.3 is an out-of-tree Linux kernel module (`>= 3.10`, Linux `6.17` support added in `9.3.0-rc.5`; RHEL7 dropped). It does not run on Wasm, macOS, Windows, or Android; mobile/browser clients (`id`, `Launchpad`) only interact indirectly with services backed by DRBD/LINSTOR storage.

## 6. Concrete Relevance to `id`, Roc, Launchpad, Super, and `Fleet`

- **`Fleet` (Homelab / Bare-Metal Kubernetes & KubeVirt Storage)**: Pin **`drbd >= 9.3.5`** (with `drbd-utils >= 9.33`) when deploying LINSTOR/Piraeus on `Fleet` NVMe nodes so all 2026 resync/bitmap deadlock fixes are included. Use **`16 KiB` or `32 KiB`** bitmap granularity for multi-TiB PostgreSQL/VM pools (cutting bitmap RAM 4x–8x without `1 MiB` random-write resync amplification) and keep `resync-without-replication` enabled for lower foreground tail latency.
- **`Super` & `Launchpad`**: Stateful homelab databases backing `Super` or self-hosted `Launchpad` control planes benefit from `9.3.5`'s bounded resync backing-device queue during node maintenance failovers.
- **`id` & Roc**: No direct coupling (Iroh/`id` uses user-space content-addressed blobs and SQLite/Turso); only relevant when hosting `id` relay or sync servers on DRBD-backed `Fleet` nodes.

## 7. Primary Citations

1. [LINBIT Community — `drbd-9.3.0` Release Announcement (Dec 1, 2025)](https://forums.linbit.com/t/drbd-9-3-0/1078)
2. [LINBIT Blog — Reducing DRBD Memory Requirements (Dec 11, 2025)](https://linbit.com/blog/reducing-drbd-memory-requirements/)
3. [LINBIT Community — `drbd-9.2.21-rc.2` and `drbd-9.3.5-rc.2` Release Notes (Nov 11, 2026)](https://forums.linbit.com/t/drbd-9-2-21-rc-2-and-drbd-9-3-5-rc-2/1305)
4. [LINBIT Community — `drbd-9.2.16-rc.1` and `drbd-9.3.0-rc.5` Release Notes (Nov 18, 2025)](https://forums.linbit.com/t/drbd-9-2-16-rc-1-and-drbd-9-3-0-rc-5/1062)
5. [LINBIT Community — `drbd-9.2.14-rc.1` and `drbd-9.3.0-rc.1` Release Notes (May 27, 2025)](https://forums.linbit.com/t/drbd-9-2-14-rc-1-and-drbd-9-3-0-rc-1/826)
6. [LINBIT DRBD 9.0 User Guide (updated Nov 23, 2026)](https://linbit.com/drbd-user-guide/drbd-guide-9_0-en/)
7. [LINBIT Blog — Exciting New DRBD Features (Nov 2025)](https://linbit.com/blog/exciting-new-drbd-features/)
