# DRBD 9.3.5 (Variable Bitmap Granularity, Resync-Without-Replication & CBT) and WinDRBD 1.2.15 (Dec 2026) / LINBIT SDS 1.0.4 for Talos, LINSTOR, and Homelab

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Series**: `research-library-lane4-b185-v1` (Refs #20785)
- **Date**: 2026-12-29
- **Status**: Living storage kernel & replication synthesis (grounded in DRBD `9.3.5` Nov 18, 2026, WinDRBD `1.2.15` Dec 9, 2026, and LINBIT SDS `1.0.4` Sep 11, 2026)

## Executive Summary

While **DRBD 9.2.x** (`9.2.21`) continues as the conservative bugfix branch, the **DRBD 9.3.x** line (reaching **`9.3.5`** on **November 18, 2026**, `api:genl2/proto:86-101,118-125/transport:23`) introduces the three largest replication-engine changes in DRBD's recent history:

1. **Variable Out-of-Sync Bitmap Granularity (`4 KiB` to `1 MiB`)**: Ends 25 years of fixed `4096 B/bit` bitmaps, cutting kernel RAM overhead on multi-terabyte volumes by up to 256× while supporting heterogeneous peer negotiation across different bitmap block sizes (plus zero-bitmap allocation for standalone devices).
2. **Resync Without Replication (Default in 9.3.x)**: Executes multi-pass bitmap clearing with live application-write mirroring disabled until the resync is nearly complete—slashing total resync duration and target write amplification on write-heavy database and VM volumes.
3. **Kernel Changed Block Tracking (`cbt-start` / `cbt-flush`) & Resync Hardening in `9.3.5`**: Uses a dedicated tracking bitmap slot to record backing-device writes for incremental backups (consumed by LINSTOR 1.36+ CBT backups) alongside critical fixes for opposite-direction `max-parallel-resyncs` stalls, backing-device resync queue starvation, receiver deadlocks during link failure on bitmap write-out, and stuck `WFBitMapT`/`Inconsistent` states.
4. **WinDRBD `1.2.15` (Dec 9, 2026) & LINBIT SDS `1.0.4`**: Brings the **DRBD `9.2.21` / `9.3.5`** replication engine to Windows with **80+ automated tests** ported from LINBIT's internal Linux DRBD9 test suite, fixing newer NVMe I/O errors (`1.2.14`) and `GFP_ZERO` unnecessary-resync bugs (`1.2.13`) for mixed Linux/Windows or HA Hyper-V clusters.

---

## 1. DRBD 9.2.x vs. DRBD 9.3.5 Feature & Behavior Matrix

| Capability                         | DRBD 9.2.x (`9.2.21`)                        | DRBD 9.3.x (`9.3.5`, Nov 18, 2026)                                                                                                     | Operational Trade-Off / Caveat                                                                                     |
| :--------------------------------- | :------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------- |
| **Out-of-Sync Bitmap Granularity** | Fixed `4 KiB/bit` (25-year legacy default)   | Tunable **`4 KiB`–`1 MiB/bit`**; mixed-granularity peers supported                                                                     | Set **at metadata creation only**; changing an existing volume currently requires metadata recreation + full sync. |
| **Standalone Bitmap Allocation**   | Always allocated                             | Can be **omitted** for standalone devices                                                                                              | Saves RAM on single-replica LINSTOR volumes until a peer is attached.                                              |
| **Default Resync Mode**            | Simultaneous live write replication + resync | **Resync without replication** (multi-pass bitmap clear, mirror enabled near completion)                                               | Faster resync & lower I/O latency under heavy writes; legacy 9.2 mode remains opt-in via config.                   |
| **Changed Block Tracking (CBT)**   | Not present                                  | Dedicated tracking bitmap slot (`cbt-start`, `cbt-flush`)                                                                              | Feeds LINSTOR 1.36+ incremental DRBD backups without full-volume scans.                                            |
| **Resync Pacing & Deadlock Fixes** | Subset backported                            | Bounded backing-device resync queue, bounded bitmap write-out RAM, fixed opposite-direction `max-parallel-resyncs` & `WFBitMapT` hangs | Prevents resync traffic from starving primary database I/O on NVMe pools.                                          |

---

## 2. Deep Dive: DRBD 9.3.5 Mechanics & Failure Modes Fixed

### 2.1 Variable Bitmap Granularity (`4 KiB`–`1 MiB`)

Historically, DRBD allocated 1 bit per `4 KiB` block per peer slot in kernel memory—meaning multi-terabyte volumes across multi-peer meshes consumed substantial pinned kernel RAM and triggered `P_PEERS_IN_SYNC` / bitmap write-out pressure on `>10 TiB` devices.

- **How 9.3.x Solves It**: Operators can configure bitmap block sizes from `4 KiB` up to `1 MiB` (e.g., `64 KiB` or `1 MiB` for large VM disks or bulk object/Nix cache volumes), and DRBD 9.3 transparently exchanges bitmaps with peers configured at different granularities.
- **Trade-Off**: Coarser granularity shrinks kernel RAM and bitmap metadata I/O, but marks a larger extent dirty per random `4 KiB` write (increasing resync transfer volume after brief peer disconnects on random-write OLTP databases). Keep `4 KiB`–`16 KiB` for PostgreSQL/etcd volumes and use `64 KiB`–`1 MiB` for large sequential/VM/backup volumes.
- **Rolling Upgrade Caveat**: Upgrading a 3-node cluster from `9.2.x` to `9.3.5` works cleanly via rolling failover (arbitrator -> secondary -> primary, unloading/reloading the kernel module), **but existing volumes keep their `4 KiB` bitmap** unless metadata is recreated with a full sync.

### 2.2 Resync Without Replication (Default)

Under heavy write workloads, DRBD 9.2's default behavior mirrored every live application write to the syncing peer _while_ simultaneously streaming background resync blocks—creating double write pressure on the resync target and extending degraded windows.

- DRBD 9.3 reverses this by running multiple background resync passes with live write mirroring **off**, clearing out-of-sync bits as it converges, and switching live write mirroring **on** only as the dirty set approaches zero.
- **9.3.5 Hardening Highlights**:
  - **Bounded Resync Queue**: Caps queued resync requests at the backing device so foreground application I/O does not stall behind background resync traffic; logs explicitly when `max-buffers` or `c-max-rate` throttles a resync.
  - **Source Page Allocation Hygiene**: Allocates resync read pages only at submission time (preventing memory bloat when `rs-discard-granularity` targets outpace source reads).
  - **State-Machine & Deadlock Fixes**: Resolves opposite-direction `max-parallel-resyncs` stalls (only the requesting side consumes a slot), eliminates receiver deadlocks when a link drops during bitmap write-out, bounds bitmap write-out memory, and fixes targets getting stuck `Inconsistent` when `P_RS_CANCEL_AHEAD` overtakes an `Ahead` transition or a weak sync source aborts.

---

## 3. WinDRBD 1.2.13–1.2.15 (Dec 2026) & LINBIT SDS 1.0.4

WinDRBD ports the Linux DRBD 9 kernel replication engine onto Windows via a kernel compatibility layer (`github.com/LINBIT/windrbd`), enabling synchronous/asynchronous block replication between Windows Server / Hyper-V nodes and Linux LINSTOR peers:

- **WinDRBD `1.2.15` (Dec 8–9, 2026)**: Bundles **DRBD `9.2.21` / `9.3.5`** and reaches **80+ passing automated tests** ported directly from LINBIT's internal Linux DRBD9 test suite—catching Windows-kernel behavioral divergences in both the compatibility layer and core DRBD engine.
- **Key Predecessor Fixes (`1.2.13` Aug 31, 2026 & `1.2.14` Oct 19, 2026)**:
  - `1.2.14`: Fixed I/O errors on newer NVMe drives under Windows.
  - `1.2.13`: Honored the `GFP_ZERO` allocation flag (eliminating spurious resyncs), honored send timeouts on connect, and exported DRBD's fault-injection framework for testing.
- **LINBIT SDS `1.0.4` (Sep 11, 2026)**: Integrates LINSTOR `1.35.0+`, LINSTOR GUI `2.6.0`, WinDRBD `1.2.13`, and streamlined OCF resource agents (`ipaddr2` no longer requires `nic=`; `filesystem` drops the `hyper-v` parameter) for HA Hyper-V deployments. (A subsequent LINBIT SDS bundle incorporating WinDRBD `1.2.15` is planned.)

---

## 4. Concrete Recommendations for `developing-today/code` (Talos, LINSTOR & Homelab)

1. **Standardize Talos / Piraeus Clusters on DRBD `9.3.5` (Ahead of Linux 7.5 Mainline)**: Prioritize `9.3.5` on Threadripper homelab and `fleet` Talos nodes for the bounded backing-device resync queue, `cbt-start`/`cbt-flush` support for LINSTOR 1.36 incremental backups, and opposite-direction `max-parallel-resyncs` deadlock fixes.
2. **Tier Bitmap Granularity by Workload Class in LINSTOR StorageClasses**: Keep `4 KiB`–`16 KiB` bitmaps for latency-sensitive random-write PostgreSQL/CloudNativePG and `etcd` PVCs, while configuring coarser `64 KiB`–`256 KiB` bitmaps at creation time for multi-terabyte media, Nix binary-cache mirrors, or KubeVirt/XCP-ng VM disks to save kernel RAM.
3. **Keep Resync-Without-Replication Enabled on Write-Heavy DB Nodes**: Leave DRBD 9.3's default resync-without-replication enabled on busy `fleet` database nodes so node-reboot recovery completes faster without doubling write IOPS on the recovering NVMe drive.
4. **Evaluate WinDRBD `1.2.15` Only for Explicit Windows/Hyper-V Storage Peers**: For pure Linux/Talos/XCP-ng homelab clusters, native Linux DRBD `9.3.5` remains the primary path; if a Windows build/GPU workstation ever joins a LINSTOR replication group, pin WinDRBD `>= 1.2.15` to pick up the `1.2.14` NVMe I/O fix and `9.3.5` engine.

---

## 5. Related Research in This Catalog

- [DRBD 9.3.5, LINSTOR Quorum, Split-Brain & NVMe-oF TCP Benchmarks](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)
- [DRBD 9 Mainline Linux 7.5 `for-next` (Dec 2026) & Talos LINSTOR Kmod Elimination](./drbd-9-mainline-linux-75-for-next-dec-2026-and-talos-linstor-kmod-elimination-2026.md)
- [LINSTOR 1.36.0: CBT Incremental DRBD Backups, Snapshot Cloning & `drbd-utils` 9.36.2](./linstor-1360-cbt-incremental-drbd-backups-snapshot-cloning-h2-durability-and-drbd-utils-9362-2026.md)
- [LINSTOR 1.35.0–1.35.3 & Piraeus Operator 2.11: Shared LVM, TLS Rotation & Split-Brain Hardening](./linstor-1350-to-1353-and-piraeus-operator-211-shared-lvm-lvmlockd-thick-snapshots-tls-cert-rotation-and-split-brain-hardening-for-talos-and-xostor-2026.md)
- [LINSTOR Gateway v2, `drbd-reactor` 1.11 & HA NVMe-oF / iSCSI / NFS](./linstor-gateway-v2-drbd-reactor-111-ha-nvmeof-iscsi-nfs-and-linbit-deployment-tool-10-2026.md)
- [Pacemaker 3.0–3.0.4, Corosync 3.1.10 & `drbd-reactor` vs. Talos LINSTOR](./pacemaker-30-to-304-and-corosync-3110-2025-2026-knet-cve-2026-35091-81666-10649-sbd-fencing-and-drbd-reactor-vs-talos-linstor-for-fleet-and-homelab-2026.md)
- [OpenZFS 2.3–2.4.5 & LINSTOR DRBD ZFS vs. LVM-Thin / QCOW2 on Talos](./openzfs-23-to-245-2025-2026-raidz-expansion-special-vdev-zvol-allocation-throttling-and-linstor-drbd-zfs-vs-lvm-thin-qcow2-on-talos-2026.md)
- [XCP-ng 8.3 LTS & Xen Orchestra 6.0–6.12: XOSTOR/LINSTOR & K8s CSI](./xcp-ng-83-lts-and-xen-orchestra-60-to-612-2025-2026-qcow2-ga-live-leaf-coalesce-xostor-linstor-k8s-csi-and-mcp-vs-talos-kubevirt-and-incusos-2026.md)

## 6. Primary Sources

- [LINBIT DRBD Official ChangeLog (`9.3.5` CBT, Pacing & Deadlock Fixes)](https://github.com/LINBIT/drbd/blob/master/ChangeLog)
- [LINBIT Blog: Exciting New DRBD Features (Variable Bitmap Granularity & Resync Without Replication)](https://linbit.com/blog/exciting-new-drbd-features/)
- [LINBIT Community: `drbd-9.3.0` Release & Rolling Upgrade Guidance](https://forums.linbit.com/t/drbd-9-3-0/1078)
- [LINBIT Community: WinDRBD `1.2.15` Released (Dec 9, 2026)](https://forums.linbit.com/t/windrbd-1-2-15-released/1340)
- [LINBIT Community: WinDRBD `1.2.13` / LINBIT SDS `1.0.4` Released (Sep 11, 2026)](https://forums.linbit.com/t/windrbd-1-2-13-linbit-sds-1-0-4-released/1271)
- [GitHub: `LINBIT/windrbd` Release History (`1.2.13`–`1.2.15`)](https://github.com/linbit/windrbd)
