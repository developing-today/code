# OpenZFS `2.3`–`2.4.5` (2025–2026): RAIDZ Expansion, `ZVOL` Special Vdevs, Allocation Throttling & LINSTOR/DRBD `ZVOL` vs. `LVM-Thin` / `QCOW2` on Talos Linux

- **Status**: Living Research Entry (Producer-complete, statically audited)
- **Category**: Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Last Verified**: 2026-12-26
- **Related Issue**: `Refs #20785`
- **Companion Entries**:
  - [Cozystack 1.7–1.8, Blockstor, LINSTOR, Talm, Talos 1.14 & DRBD/ZFS Gotchas](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)
  - [DRBD 9 Mainline Linux 7.5 `for-next` (Dec 2026) & Talos/LINSTOR Kmod Elimination](./drbd-9-mainline-linux-75-for-next-dec-2026-and-talos-linstor-kmod-elimination-2026.md)
  - [LINSTOR 1.36.0 CBT Incremental DRBD Backups, Snapshot Cloning & H2 Durability](./linstor-1360-cbt-incremental-drbd-backups-snapshot-cloning-h2-durability-and-drbd-utils-9362-2026.md)
  - [Talos Linux 1.15 Hypervisor, TPM Lock & Sidero Omni 1.15](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
  - [XCP-ng 8.3 LTS & XOSTOR Refresh (4Kn/Largeblock & DRBD Caveats)](./xcp-ng-83-lts-and-xostor-2025-2026-refresh-xo-lite-4kn-largeblock-drbd-panic-caveats-and-talos-incusos-comparison-2026.md)
  - [IncusOS with LINSTOR vs. Talos Linux and XCP-ng for Threadripper Homelab](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)
  - [Velero 1.18–1.19.0 Block Data Mover & VolSync on Talos with LINSTOR DR](./velero-118-to-1190-block-data-mover-and-volsync-2025-2026-cncf-sandbox-csi-snapshots-post-minio-s3-worm-and-linstor-dr-on-talos-2026.md)

## Executive Summary

Across 2025–2026, **OpenZFS `2.3` through `2.4.5`** landed the largest operational upgrade to ZFS in a decade—shipping RAIDZ expansion, `zfs rewrite -P`, Fast Dedup, Direct/Uncached IO, unified allocation throttling, slow child vdev sit-out, AVX2 AES-GCM, and `ZVOL` support on special allocation vdevs ([Phoronix OpenZFS 2.3](https://www.phoronix.com/news/OpenZFS-2.3-Released); [Phoronix OpenZFS 2.4](https://www.phoronix.com/news/OpenZFS-2.4-Released); [GitHub `openzfs/zfs` Releases](https://github.com/openzfs/zfs/releases)).

At the same time, December 2026 thin-block benchmarks from Cozystack's Blockstor team crystallized a sharp **workload-split decision threshold** for **LINSTOR / DRBD** clusters on **Talos Linux** and Threadripper homelabs ([Cozystack Blockstor Benchmarks, Dec 8, 2026](https://cozystack.io/blog/2026/12/blockstor-block-storage-benchmarks/)):

1. **Database / Sync-Write / Low-Latency Volumes Belong on `LVM-thin`**: Without snapshots, `LVM-thin` beats ZFS `ZVOL` by **2–3× on writes**, delivers **26 µs** single-queue reads (vs. 21 µs raw LVM), uses almost zero host RAM (no 16 GB ARC), and avoids ZFS's **148 ms p99 write latency** TXG-flush stalls.
2. **Snapshot-Heavy VM / Read-Heavy Volumes Favor ZFS `ZVOL` (or `QCOW2` + `LVM`)**: Once a snapshot exists, `LVM-thin` random writes collapse **5×** (to 188 IOPS in the COW sync test) and `QCOW2` halves (418 IOPS), whereas **`ZVOL` copies nothing and holds steady at ~40,000 IOPS**—making ZFS compelling specifically for snapshot-heavy or read-dominant pools (90% of bare-device parallel reads) where RAM for ARC is abundant.

## OpenZFS `2.3` → `2.4.5` Release Timeline & Feature Audit

| Release     | Date         | Kernel Floor / Ceiling             | Headline Capabilities & Operational Impact                                                                                                                                                                                                |
| :---------- | :----------- | :--------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`2.3.0`** | Jan 13, 2025 | Linux 4.18–6.12; FreeBSD 13.3–14.2 | RAIDZ expansion (`zpool attach`), Fast Dedup (with quota & pruning), Direct I/O ([Phoronix](https://www.phoronix.com/news/OpenZFS-2.3-Released))                                                                                          |
| **`2.4.0`** | Dec 18, 2025 | Linux 4.18–6.18; FreeBSD 14–16     | Unified allocation throttling, slow child vdev "sit out", ZIL + `ZVOL` on special vdevs (`#14876`), `zfs rewrite -P`, Uncached IO fallback, AVX2 AES-GCM, default quotas ([Phoronix](https://www.phoronix.com/news/OpenZFS-2.4-Released)) |
| **`2.4.1`** | Feb 25, 2026 | Linux 4.18–6.19                    | Linux 6.19 compatibility, RISC-V/PowerPC 6.18 fixes ([Phoronix](https://www.phoronix.com/news/OpenZFS-2.4.1-Released))                                                                                                                    |
| **`2.4.3`** | Jun 12, 2026 | Linux 4.18–7.0                     | Stability fixes alongside `2.3.8` / `2.2.10` ([Phoronix](https://www.phoronix.com/news/OpenZFS-2.4.3-Released))                                                                                                                           |
| **`2.4.4`** | Aug 21, 2026 | Linux 4.18–7.2                     | Linux 7.2 support + backports to `2.3.9` / `2.2.11` ([Phoronix](https://www.phoronix.com/news/OpenZFS-2.4.4-Released))                                                                                                                    |
| **`2.4.5`** | Dec 2026     | Linux 7.x series                   | Latest `2.4` maintenance release alongside `2.3.10` ([GitHub Releases](https://github.com/openzfs/zfs/releases))                                                                                                                          |

### High-Impact `2.3`–`2.4` Capabilities & Misconfiguration Traps

1. **RAIDZ Expansion + `zfs rewrite -P` (`2.3.4+` / `2.4.0`)**: Expanding a RAIDZ vdev one disk at a time makes free space immediately available, **but existing blocks retain their old parity ratio until rewritten** ([Klara Systems, Oct 7, 2026](https://klarasystems.com/articles/zfs-misconfigurations-how-to-fix-part-2/)). OpenZFS `2.4.0` (backported to `2.3.4+`) adds `zfs rewrite -P`, which rewrites blocks in place to reclaim the new stripe width while preserving logical birth time so incremental `zfs send` streams do not blow up ([Phoronix OpenZFS 2.4](https://www.phoronix.com/news/OpenZFS-2.4-Released)).
2. **Fast Dedup Is Not an In-Place Upgrade**: Fast Dedup adds dedup table (DDT) quotas and pruning, but only applies to **newly created** dedup tables; legacy DDT pools have no in-place upgrade path, and blanket pool-wide dedup still punishes RAM ([Klara Systems](https://klarasystems.com/articles/zfs-misconfigurations-how-to-fix-part-2/)).
3. **Unified Allocation Throttling & Slow Child Vdev Sit-Out (`2.4.0`)**: Throttling caps outstanding allocations per vdev to curb metaslab fragmentation and burst write-latency spikes, while temporary exclusion lets a pool stop stalling on a single retrying/failing child vdev ([Medium OpenZFS 2.4 Guide, Oct 20, 2026](https://medium.com/@nas-storage/zfs-allocation-throttling-nas-admins-should-know-what-openzfs-2-4-changes-71e380071432)). Treat sit-out strictly as a **mitigation that must trigger an alert**—never an unattended repair.
4. **ZIL + `ZVOL` Writes on Special Vdevs (`#14876`)**: OpenZFS `2.4` allows ZIL and `special_small_blocks` (including non-power-of-two thresholds) to land `ZVOL` block writes on fast mirror NVMe special vdevs ([Phoronix OpenZFS 2.4](https://www.phoronix.com/news/OpenZFS-2.4-Released)). Because losing a special vdev loses the entire pool, special vdevs MUST match or exceed main-pool redundancy (at least 2-way or 3-way mirror) and be monitored so they never fill and silently spill back to slower vdevs.
5. **Direct IO & Uncached IO Fallback**: OpenZFS `2.3` Direct IO bypasses ARC for aligned I/O, and `2.4` adds a lightweight Uncached IO fallback when requests are unaligned—useful for databases that already manage their own buffer pool (e.g., PostgreSQL / CloudNativePG) so double-caching does not starve host RAM.

## Dec 2026 Block Backend Benchmarks: `ZVOL` vs. `LVM-Thin` vs. `QCOW2` Under DRBD

In December 2026, the Cozystack Blockstor team benchmarked the three primary thin block backends underneath DRBD (`volblocksize=16K`, `ashift=12`, 16 GB ARC cap for `ZVOL`; default `LVM-thin`; `qemu-storage-daemon` `vduse-blk` 4-queue `cache.direct=on` `aio=native` 64K cluster for `QCOW2`) ([Cozystack Blockstor Benchmarks, Dec 8, 2026](https://cozystack.io/blog/2026/12/blockstor-block-storage-benchmarks/)):

| Metric                                             | `LVM-thin`                              | `QCOW2` + `LVM` (`vduse-blk`)           | ZFS `ZVOL` (`16K`, 16 GB ARC)                    |
| :------------------------------------------------- | :-------------------------------------- | :-------------------------------------- | :----------------------------------------------- |
| **Bare-device write throughput (QD=128 / 4 jobs)** | Strong (baseline leader)                | High                                    | Weakest (**19%** at QD=128; **42%** with 4 jobs) |
| **Parallel read throughput**                       | High                                    | High                                    | **90%** of bare device                           |
| **Single-queue read latency**                      | **26 µs** (vs. 21 µs raw LVM)           | Higher (userspace daemon)               | Higher                                           |
| **Write + `fsync` commit cycle**                   | **250–277 µs** (vs. 40 µs raw LVM)      | 250–277 µs                              | 250–277 µs, plus **148 ms p99** TXG flush stalls |
| **Post-snapshot random writes (COW phase)**        | Drops **5×** (188 IOPS sync / 13k copy) | Drops **2×** (418 IOPS sync / 23k copy) | **0% drop (~40,000 IOPS flat)**                  |
| **Post-copy steady-state IOPS**                    | ~78,000 IOPS                            | ~109,000 IOPS                           | ~37,000 IOPS                                     |
| **Host RAM overhead (100 volumes)**                | **Near zero**                           | 5–8 GB (`qemu-storage-daemon` procs)    | Shared ARC (up to configured cap, e.g. 16 GB)    |

### LINSTOR + ZFS Operational Caveats

- **Native ZFS Encryption Cloning Limitation**: LINSTOR cannot cleanly clone an existing volume residing on a ZFS native-encrypted pool ([LINBIT Community Forum](https://forums.linbit.com/t/is-zfs-recommended/339)). If encryption at rest is required with LINSTOR snapshots/clones, prefer LINSTOR's LUKS layer (or hardware SED) over ZFS native pool encryption.
- **Talos Linux Image Factory & `UserVolumeConfig` Ordering**: Running LINSTOR + DRBD + ZFS on Talos Linux requires declaring both `siderolabs/drbd` and `siderolabs/zfs` in an Image Factory schematic (`factory.talos.dev/schematics`) and applying `VolumeConfig` / `UserVolumeConfig` **before** `talosctl reset --wipe-mode all`, because Talos refuses to repartition a disk already in use ([Pim Widdershoven, May 19, 2026](https://www.pimwiddershoven.nl/entry/storage-on-talos-linux-with-linstor-and-drbd/); [Cozystack CVE-2026-53359 Runbook, Jul 14, 2026](https://cozystack.io/blog/2026/07/fixing-cve-2026-53359-januscape-talos-linux/)). Rolling kernel/extension upgrades MUST proceed one node at a time across adjacent minors while verifying `etcd` and DRBD sync health.

## Concrete Recommendations for `developing-today/code` (Threadripper Homelab, Talos & `fleet`)

1. **Use Dual LINSTOR StorageClasses Instead of One-Size-Fits-All**:
   - **`linstor-lvm-thin` (Default for Databases & Sync-Heavy `fleet` State)**: Back PostgreSQL (`CloudNativePG`), `etcd`, `SpiceDB`, and `Turso` sync-write volumes with `LVM-thin` to avoid ZFS's 148 ms p99 TXG stalls, cut write CPU cost, and preserve RAM for database buffer pools.
   - **`linstor-zfs-zvol` (Snapshot-Heavy VMs, `KubeVirt`, & Read-Heavy Artifacts)**: Use OpenZFS `2.4.5+` `ZVOL` pools for `KubeVirt` VM disks, Velero/VolSync frequent-snapshot workloads, and read-heavy media/cache tiers where zero-copy snapshot stability (~40k IOPS flat) outweighs peak raw write IOPS.
2. **Pin Talos Linux Extensions via Declarative Image Factory Schematics**: Track exact `siderolabs/drbd` + `siderolabs/zfs` schematic IDs in GitOps and verify OpenZFS kernel compatibility whenever bumping Talos Linux (`6.18`–`7.2+` kernels require OpenZFS `2.4.4+`; DRBD 9 mainline Linux `7.5` `for-next` will eventually drop the out-of-tree `drbd` kmod).
3. **Avoid ZFS Native Encryption Under LINSTOR**: Keep LINSTOR pools unencrypted at the ZFS dataset layer and apply LUKS/CSI encryption if needed so LINSTOR snapshot cloning remains reliable.
4. **Gate OpenZFS `2.4` Special Vdevs & Fast Dedup Behind Explicit Sizing Audits**: Only enable `special_small_blocks` for `ZVOL`s on mirrored NVMe special vdevs with Prometheus capacity alerts, and keep Fast Dedup disabled by default on general Kubernetes storage pools.

## Verification Checklist for Future Homelab / Talos Storage PRs

- [ ] Verify Talos Image Factory schematic includes `siderolabs/drbd` and `siderolabs/zfs` matching the target kernel series (`OpenZFS >= 2.4.4` for Linux 7.2+).
- [ ] Configure explicit ARC ceiling (`zfs_arc_max`) on Talos nodes so ZFS ARC never starves Kubernetes pods or `KubeVirt` VMs.
- [ ] Run `fio` sync-write (`fsync=1`) and post-snapshot random-write benchmarks on both `linstor-lvm-thin` and `linstor-zfs-zvol` StorageClasses on Threadripper NVMe hardware to confirm p99 latency bounds before promoting workloads.
