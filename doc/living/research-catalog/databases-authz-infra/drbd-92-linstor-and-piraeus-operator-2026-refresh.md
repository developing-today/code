# DRBD 9.2.20 / 9.3.5, LINSTOR 1.35 & Piraeus Operator v2.11+ (Late-2026 Refresh)

- **Slug**: `drbd-92-linstor-and-piraeus-operator-2026-refresh`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b054`
- **Status**: `r2` (deep-dive refresh)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Talos Linux v1.14–v1.15.0 (Talos Hypervisor & CRI TPM Lock) & Sidero Omni 1.15](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
  - [XCP-ng 8.3 LTS & XOSTOR (2025-2026 Refresh): XO Lite, 4Kn/Largeblock & DRBD Caveats](./xcp-ng-83-lts-and-xostor-2025-2026-refresh-xo-lite-4kn-largeblock-drbd-panic-caveats-and-talos-incusos-comparison-2026.md)
  - [OpenEBS Mayastor SPDK NVMe-oF on Talos Linux vs. LINSTOR/DRBD](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md)
  - [Longhorn v1.8–v1.13 SPDK v2 Data Engine, Interrupt Mode & Talos Linux](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md)
  - [Rook-Ceph 1.20–1.21.5 msgr2, RBD QoS & Automated OSD Replacement on Talos](./rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md)
  - [Starter: Piraeus v2.11+ NRI Volume QoS & DRBD 9.3.5 on Talos 1.15 Homelab](./piraeus-211-nri-volume-qos-and-drbd-935-on-talos-115-homelab-starter.md)

## Executive Summary

The **LINBIT DRBD + LINSTOR + Piraeus Operator v2** stack went through its highest-impact hardening cycle in years across August–November 2026 ([DRBD 9.2.20 & 9.3.4 Announcement](https://forums.linbit.com/t/drbd-9-2-20-and-drbd-9-3-4/1275), [LINBIT Downloads](https://linbit.com/downloads/), [LINSTOR 1.35.0 Release](https://forums.linbit.com/t/linstor-server-1-35-0-release/1262), [Piraeus Operator Releases](https://github.com/piraeusdatastore/piraeus-operator/releases)):

1. **DRBD `9.2.20` & `9.3.4` (Sept 15, 2026) -> `9.3.5` (Nov 18, 2026)**: LINBIT's largest single bugfix release — driven by a new **deterministic DRBD timing simulator** and custom static analyzers — closed longstanding bitmap lifetime panics (`NULL` dereference, concurrent `drbd_bm_free()`, missing bitmap in `drbd_set_sync()`), silent split-brain / equal-UUID divergence paths, diskless Primary peer-loss hangs, `drbdadm disconnect` two-phase-commit deadlocks, and kernel memory corruption from malformed peer payloads.
2. **LINSTOR `1.35.0`–`1.35.3` (Aug–Oct 2026)**: Added cross-node snapshot registration for shared storage pools, **thick LVM (`LVM`) snapshot create/delete/restore/rollback**, and a turnkey `linstor-controller-ha-setup` script using the `drbd-reactor` promoter (optionally with a virtual IP).
3. **Piraeus Operator `v2.11.0+` (2026)**: Raised minimum Kubernetes to `v1.30`, bundled **LINSTOR `1.35.2` + LINSTOR CSI `1.13.1` + DRBD `9.3.4`**, added **full automatic TLS certificate rotation** across all components, `LinstorCluster.spec.maxConcurrentEvacuations`, custom `lvcreate`/`zpool create` pool arguments, **NRI-enforced per-volume QoS**, shared LVM pools (`lvmPool.sharedSpace`), `fsGroupPolicy: File` for RWX filesystem volumes, and fixed an HA Controller bug that could erroneously trigger failover during snapshots.

## Architecture & Key Changes (Verified)

### 1. DRBD `9.2.20` / `9.3.4`–`9.3.5` Correctness & Security Hardening

- **Deterministic Simulator & Static Analysis**: Philipp Reisner noted that LINBIT spent ~6 months building a deterministic DRBD protocol simulator and DRBD-specific static analyzers, allowing the team to reproduce rare multi-node timing races that regular VM tests missed ([DRBD 9.2.20 & 9.3.4](https://forums.linbit.com/t/drbd-9-2-20-and-drbd-9-3-4/1275)).
- **Bitmap Lifetime & Attach/Detach Panics**: Fixed `NULL` bitmap dereferences in peer device stats, missing bitmaps in `drbd_set_sync()`, concurrent `drbd_bm_free()` races, and freeing a bitmap already published by a subsequent attach — directly addressing the class of DRBD bitmap panics previously observed in hypervisor deployments.
- **Data Integrity & `WRITE_POSTPONE`**: Added the `WRITE_POSTPONE` feature flag so a sync target cannot silently overwrite acknowledged writes with older resync data when the sync source loses a diskless primary. Fixed equal-UUID reconciliation so out-of-sync bits survive a resync-free reconnect and drive reconciliation instead of leaving two `UpToDate` nodes with divergent blocks.
- **Diskless Primary & Two-Phase Commit**: Diskless Primaries losing a peer now rotate the current UUID and outdate far-away members before resuming I/O (preventing promotion freezes). Fixed two-phase-commit `state_sem` leaks and hanging `drbdadm disconnect` commands.
- **Network Security Hardening**: Patched kernel memory corruption triggered by a malicious or MITM peer sending out-of-range payload, drain, or digest sizes, plus a divide-by-zero from bogus peer block sizes.

### 2. LINSTOR `1.35.x` & Piraeus Operator `v2.11+` Operational Upgrades

- **Turnkey Controller HA (`linstor-controller-ha-setup`)**: Automates HA controller promotion via `drbd-reactor` with an optional virtual IP ([LINSTOR 1.35.0](https://forums.linbit.com/t/linstor-server-1-35-0-release/1262), [LINSTOR 1.35.3](https://forums.linbit.com/t/linstor-server-1-35-3-release/1295)).
- **Kubernetes Day-2 Ergonomics in Piraeus `v2.11+`**:
  - **Automatic TLS Rotation**: All operator-managed components now pick up rotated TLS certificates without manual pod restarts — a huge win alongside `cert-manager` on Talos ([Piraeus Operator Releases](https://github.com/piraeusdatastore/piraeus-operator/releases)).
  - **Evacuation Throttling**: `LinstorCluster.spec.maxConcurrentEvacuations` prevents simultaneous node drains from saturating cluster network/NVMe bandwidth.
  - **NRI-Backed Volume QoS**: Volume IOPS/bandwidth limits are enforced at Pod startup via a Node Resource Interface (NRI) plugin.
  - **Snapshot Failover Fix & S3 Incremental Snapshots**: Fixed an HA Controller race where taking a snapshot could accidentally initiate resource failover, and hardened incremental S3 snapshot shipping.

## Design Trade-Offs & Failure Modes

| Dimension                    | LINSTOR + DRBD `9.3.5` (Piraeus `v2.11+`)                                                            | OpenEBS Mayastor (SPDK)                                                   | Longhorn `v1.13` (SPDK v2)                           |
| ---------------------------- | ---------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- | ---------------------------------------------------- |
| **Data Path**                | Kernel-space DRBD block replication (no dedicated CPU polling cores)                                 | User-space SPDK NVMe-oF (dedicated polling cores; CFS throttling caveats) | User-space SPDK v2 (interrupt mode reduces idle CPU) |
| **Homelab Power / CPU Idle** | Very low idle CPU & power on 3-node Threadripper cluster                                             | High idle power if polling cores are pinned                               | Moderate with v2 interrupt mode                      |
| **Talos Linux Integration**  | Requires Talos `drbd` system extension matching exact kernel ABI                                     | Pure userspace (hugepages + NVMe-oF)                                      | Pure userspace (iSCSI/SPDK extensions)               |
| **Failure Mode Watchouts**   | Kernel module version skew across upgrades; split-brain requires quorum (`>=3` nodes or tie-breaker) | CFS throttling & hugepage exhaustion                                      | Rebuild amplification on large volumes               |

- **Upgrade Gotchas (Verified)**:
  - **RBAC Change in Piraeus**: Recent Piraeus releases tightened secret RBAC (removing default cluster-wide secret read); operators using **LINSTOR S3 Backups** must follow the upgrade guide to grant explicit secret access ([Piraeus Operator Releases](https://github.com/piraeusdatastore/piraeus-operator/releases)).
  - **Thick LVM Snapshots**: Each thick `LVM` snapshot in LINSTOR `1.35` reserves the origin's full size, so thin LVM (`LVM_THIN`) or ZFS remains preferable for space-efficient homelab snapshots.

## Relevance to `developing-today/code` (Threadripper Homelab, Talos `1.15`, Fleet)

- **Strongest Low-Idle-Power Storage Backbone for Talos `1.15`**: With DRBD `9.3.4`/`9.3.5` closing major bitmap/split-brain races and Piraeus `v2.11+` adding automatic TLS rotation, evacuation throttling, and NRI volume QoS, **Piraeus + LINSTOR + DRBD** remains the lowest-overhead replicated block store for stateful homelab workloads (PostgreSQL/CNPG, CockroachDB, KubeVirt VMs) on Talos Linux — provided Talos Image Factory ships the matching `drbd 9.3.5` system extension for Linux `7.3.10`.
- **RBAC Hygiene**: Piraeus's tighter secret RBAC aligns directly with our least-privilege security posture across Fleet and homelab clusters.

## Primary Citations

1. [drbd-9.2.20 and drbd-9.3.4 Release Announcement (LINBIT Community, Sept 15, 2026)](https://forums.linbit.com/t/drbd-9-2-20-and-drbd-9-3-4/1275) — Deterministic simulator, bitmap lifetime fixes, `WRITE_POSTPONE`, diskless Primary & 2PC fixes, peer payload memory-corruption fixes.
2. [LINBIT Software Downloads](https://linbit.com/downloads/) — `drbd-9.3.5.tar.gz` (Nov 18, 2026), `drbd-9.3.4.tar.gz` & `drbd-9.2.20.tar.gz` (Sept 15, 2026).
3. [linstor-server 1.35.0 Release Announcement (LINBIT Community, Aug 27, 2026)](https://forums.linbit.com/t/linstor-server-1-35-0-release/1262) — Shared storage pool snapshots, thick LVM snapshots, `linstor-controller-ha-setup`.
4. [linstor-server 1.35.3 Release Announcement (LINBIT Community, Oct 21, 2026)](https://forums.linbit.com/t/linstor-server-1-35-3-release/1295) — 1.35 branch maintenance release.
5. [Piraeus Operator Releases (GitHub)](https://github.com/piraeusdatastore/piraeus-operator/releases) — `v2.11.0+`, LINSTOR `1.35.2` / CSI `1.13.1` / DRBD `9.3.4`, TLS rotation, `maxConcurrentEvacuations`, NRI QoS, shared LVM pools, RBAC cleanup.
