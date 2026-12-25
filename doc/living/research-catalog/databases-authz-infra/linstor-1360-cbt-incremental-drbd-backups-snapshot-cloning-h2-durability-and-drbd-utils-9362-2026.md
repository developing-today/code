# LINSTOR 1.36.0 & `drbd-utils` 9.36.2 (December 2026): Changed Block Tracking (CBT) Incremental DRBD Backups, Snapshot Cloning Rework, H2 Crash Durability, and Talos/Container Hardening

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Status**: Living Research Entry (Audited 2026-12-25)
- **Target Releases**: `linstor-server 1.36.0` (December 22, 2026), `drbd-utils v9.36.2` (December 16, 2026), `linstor-client 1.30.2`
- **Primary Sources**:
  - [LINBIT Community: `linstor-server 1.36.0` Release Announcement (2026-12-22)](https://forums.linbit.com/t/linstor-server-1-36-0-release/1356)
  - [LINBIT Community: `drbd-utils v9.36.2` Release Announcement (2026-12-16)](https://forums.linbit.com/t/drbd-utils-v9-36-2/1348)
  - [LINBIT `linstor-server-1.36.0.tar.gz`](https://pkg.linbit.com//downloads/linstor/linstor-server-1.36.0.tar.gz)
  - [LINBIT `drbd-utils-9.36.2.tar.gz`](https://pkg.linbit.com//downloads/drbd/utils/drbd-utils-9.36.2.tar.gz)
- **Related Research**:
  - [LINSTOR 1.35.2, DRBD 9.3.4 & Piraeus 2.11: Consistency Groups, QoS & RWX](./linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026.md)
  - [DRBD 9.3.5, LINSTOR Quorum, Split-Brain & NVMe/TCP Benchmarks](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)
  - [DRBD 9 Mainline Linux 7.5 `for-next` (Dec 2026) & Talos LINSTOR Kmod Elimination](./drbd-9-mainline-linux-75-for-next-dec-2026-and-talos-linstor-kmod-elimination-2026.md)
  - [Piraeus LINSTOR 2.12, DRBD 9.3.4 & XCP-ng 8.3 XOSTOR Late-2026 Refresh](./piraeus-linstor-212-drbd-934-and-xcp-ng-83-xostor-late-2026-refresh.md)
  - [Cozystack 1.7 to 1.8, `blockstor-go`, LINSTOR, Talm & Talos 1.14 DRBD/ZFS Gotchas](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)

---

## Executive Summary

Released three days apart in late December 2026, **`linstor-server 1.36.0`** (December 22, 2026) and **`drbd-utils v9.36.2`** (December 16, 2026) close several long-standing operational gaps in the LINBIT DRBD/LINSTOR storage stack used across Talos Linux/Piraeus Kubernetes clusters, Threadripper homelab nodes, and XCP-ng XOSTOR deployments:

1. **Changed Block Tracking (CBT) for Incremental DRBD Backups**: LINSTOR 1.36.0 introduces native CBT snapshots and temporary read-only CBT sessions (requiring **DRBD 9.3.5** and **`drbd-utils 9.36.0+`**), enabling external backup tools and CSI/hypervisor pipelines to read only extents changed since the previous CBT bookmark—plus never-written extents—without full-volume scans.
2. **Snapshot-Backed Cloning & Parallel `qemu-img` Direct I/O**: Clones now source from an immutable, managed `CF_<hash>` snapshot taken while the source is suspended (fixing LVM-thin write-drift bugs) and copy via `qemu-img` with direct I/O and parallel requests (`Clone/Tool`, `Clone/ParallelRequests`) instead of single-threaded `dd`.
3. **Crash-Safe Control Plane & Leaner K8s CRD Backend**: Embedded H2 now fsyncs on every commit (eliminating 30-second power-loss metadata windows), while the Kubernetes CRD database backend replaces Vert.x/Netty with the **JDK HTTP client**, shedding ~6 MB of dependencies and fixing a startup `SpaceTracking` `ConcurrentModificationException` (GitHub `#585`).
4. **Critical Correctness, Security & Container/Talos Fixes**: Eliminates a shared-storage-pool split-brain bug on inactive-copy deletion, enforces `drbdsetup forget-peer` before DRBD node-ID reuse, switches LUKS key erasure from `shred` to `cryptsetup luksErase` (fixing silent key-retention failures on `uutils` coreutils / Ubuntu 26.04), resolves storage-pool I/O sizes without `udev` in containerized satellites (GitHub `#593`, `#604`), and pairs with `drbd-utils v9.36.2` to fix `drbdmeta` bitmap tail-bit OOS leaks, >32 MiB `restore-md` truncation, and `day0` UUID bugs.

---

## Architecture & Technical Deep Dive

### 1. Changed Block Tracking (CBT) for DRBD Snapshots

- **Prerequisites**: DRBD kernel module **`9.3.5+`** (see [DRBD 9.3.5 quorum & NVMe/TCP audit](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)) and **`drbd-utils 9.36.0+`** (recommended: **`9.36.2`**).
- **Lifecycle**:
  1. Creating a snapshot with the `CBT` flag starts a new DRBD tracking interval, records all blocks modified since the previous CBT snapshot, and stores its bookmark identifier in the `Cbt/Id` property.
  2. To read an incremental delta, a backup controller opens a **CBT session**. LINSTOR restores the snapshot into a temporary read-only resource—either on a caller-selected node or on a node chosen automatically by LINSTOR (preferring a node holding the snapshot where the resource is not currently in use).
  3. The session exposes paged lists of **changed extents** since the prior CBT bookmark as well as **never-written extents**, allowing backup engines to skip both unchanged and unallocated blocks.
  4. Idle CBT sessions auto-terminate after 30 minutes (configurable via `Cbt/SessionIdleTimeout`) and report both start and expiration timestamps. A `1.36.0-rc.1` fix also prevents `still in use` errors when closing a CBT session immediately after device close.
- **Architectural Significance**: Previously, block-level incremental backups on LINSTOR relied on storage-backend-specific primitives (e.g., ZFS `send -i` or LVM-thin `thin_delta`). DRBD-layer CBT decouples incremental backup orchestration from the underlying local pool driver, making uniform incremental backups feasible across mixed LVM-thin, ZFS, and thick-LVM nodes.

### 2. Reworked Snapshot Cloning & `qemu-img` Copy Path

- **Correctness Fix**: Every clone now creates a regular managed snapshot named `CF_<hash>` of the source resource. For LVM-thin, clones are derived from the snapshot taken **while the source was suspended** rather than from the source volume after resume—preventing divergent post-resume writes across multi-volume resources. `CF_<hash>` cannot be deleted manually while the clone is active and is automatically cleaned up on completion or failure; upgrading to `1.36.0` also purges stale `linstor_clone_snapshot` LVM snapshots left by prior interrupted clones.
- **Performance Upgrade**: Full-copy clones and thick LVM snapshot restores now invoke `qemu-img` (direct I/O + parallel I/O requests) whenever `qemu-img` is present on the satellite, falling back to `dd` otherwise. Operators can tune behavior via `Clone/Tool` and `Clone/ParallelRequests`.
- **Cache Flush Ordering**: `CACHE` and `WRITECACHE` layers beneath the top layer are now flushed *before* suspending I/O for snapshots/clones so a suspended `dm-cache` cannot stall peer suspend coordination.

### 3. Control-Plane Durability, K8s CRD Stack & Operational Hygiene

| Area | Change in `linstor-server 1.36.0` | Trade-Off / Operational Note |
| :--- | :--- | :--- |
| **H2 Database Durability** | Syncs on every commit by default, eliminating loss of the last 30s of commits during abrupt power loss. | Higher write latency on slow/HDD controller disks; revertible via `jdbc_write_delay = 500` and `jdbc_retention_time = 45000` under `[db]` in `linstor.toml`. |
| **K8s CRD Backend** | Replaces Vert.x/Netty with the standard **JDK HTTP client**; fixes startup `ConcurrentModificationException` in `SpaceTracking` (`#585`). | Drops ~6 MB of third-party dependencies and Netty CVE exposure for Piraeus/Kubernetes deployments (see [Piraeus 2.12 & XOSTOR refresh](./piraeus-linstor-212-drbd-934-and-xcp-ng-83-xostor-late-2026-refresh.md)). |
| **Controller REST Stack** | Upgraded to Jersey 4 (Jakarta REST 4.0), HK2 4, and Guice 7 (API unchanged). | Standardizes error responses for clone, external-file status, and `drbd-reactorctl` endpoints to `ApiCallRc` lists. |
| **Drop-in Config & Client Discovery** | Reads sorted `*.toml` drop-ins from `controller.d/` and `satellite.d/` (`allowExtFiles` merges additively); satellites publish controller address to `/run/linstor/linstor-client.conf`. | Eliminates manual `LS_CONTROLLERS` flags on satellite hosts and simplifies GitOps/Talos config overlays. |
| **Observability & Metrics** | Adds Prometheus `linstor_resource_open` (debounced at 250 ms), `linstor_resource_definition_tiebreaker_missing`, `DRBD_DISKLESS`/`TIE_BREAKER` flags on `linstor_resource_flag`, paginated `GET /v1/view/error-reports`, request-scoped log IDs across controller+satellite, and `definition_size_kib`/`usable_size_kib` (used by `linstor-client 1.30.2`). | Direct alerting for missing auto-tiebreakers before quorum loss; `drbdadm adjust` ErrorReports now redact DRBD shared secrets. |

### 4. Storage Safety, Containerized Satellites & `drbd-utils v9.36.2`

- **Containerized / Talos Satellites (`udev`-free)**: Satellites now resolve block devices by major/minor device number when names are absent from `sysfs` (GitHub `#593`, `#604`), fixing storage-pool I/O size detection inside minimal containers (such as Piraeus/Talos satellites where `udev` is absent) and suppressing partial/default queue-limit publication on read failure.
- **LUKS Key Erasure & `uutils` Coreutils**: Satellites running `uutils` coreutils (e.g., Ubuntu 26.04) previously failed LUKS deletion and backup shipping (unrecognized `timeout`), and retried deletion removed the volume *without erasing its encryption keys*. LINSTOR 1.36.0 switches LUKS key destruction to `cryptsetup luksErase` on all distributions.
- **DRBD Node-ID & Shared Pool Split-Brain Fixes**:
  - Deleted resource node IDs are held back until all remaining diskful peers execute `drbdsetup forget-peer`; satellites retroactively clean unknown peer slots (explicitly skipped on DRBD `9.2.20` and `9.3.4`).
  - Deleting an `INACTIVE` copy in a shared storage pool no longer runs `del-peer`/`forget-peer` on the node ID shared with the active copy (preventing connection drops, bitmap resets, and split-brain while a Primary is writing).
  - Thin non-initial replicas now attach as `Inconsistent` and resync from the initial replica rather than falsely claiming `UpToDate`.
  - Automatic `discard-granularity` aligns to DRBD block size (fixing 4k block devices) and disables discards on thin pools with chunks > 128 MiB; `StorDriver/DiscardOnDelete` releases space on underlying VDO/thin pools.
- **`drbd-utils v9.36.2` (Mandatory Companion)**:
  - **`drbdmeta apply-al` / `repair-md` tail-bit fix**: Volumes not a multiple of 128 KiB could get bitmap bits set past device end, leaving a permanent standing `n_oos` count after resync. `repair-md` (invoked automatically by `drbdadm` before attach) now scrubs legacy tail bits.
  - **UUID & `day0` fixes**: `repair-md` clears self-slot bitmap UUIDs (preventing `StandAlone` after a SyncSource crash) and aligns `day0` UUID selection with DRBD `9.2.21` / `9.3.5` (preventing `unrelated data` errors on newly added replicas).
  - **`restore-md` > 32 MiB silent truncation fix**: Previously wrote only the first 32 MiB of bitmap areas > 32 MiB while reporting success (and segfaulted in `verify-dump` / `--max-peers`). Operators who previously ran `restore-md` on large bitmaps should verify restored bitmaps against dumps.
  - **`drbdsetup show` TLS & SELinux IPv6 fixes**: Stops truncating TLS key descriptions at whitespace (ending spurious `drbdadm adjust` diffs) and allows `drbd_t` to read `/proc/net` for Pacemaker IPv6 discovery.
  - **Packaging Caveat**: LINBIT explicitly noted that `drbd-utils 9.36.2` is **not** uploaded to the Ubuntu Launchpad PPA (the next PPA upload will be `9.37.0`); clusters using the PPA must pull from official LINBIT packages or build from the `9.36.2` tarball/git tag (`LINBIT/drbd-utils@dde7563`).

---

## Upgrade Breaking Changes & Failure Modes to Watch

1. **Plain HTTP vs. HTTPS (`[http] enabled = false`)**: Disabling `[http]` now disables *only* plain HTTP while keeping HTTPS active (GitHub `#595`). Verify firewall/ingress assumptions if you previously used `[http] enabled = false` as a kill switch.
2. **Token Authentication Fail-Closed**: LINSTOR no longer auto-disables token authentication when no valid tokens remain; all REST requests are rejected until explicitly disabled via `linstor-config disable-token-auth`.
3. **Secondary-Open Protection**: Delete, deactivate, and rollback operations are now rejected while a DRBD device is open even read-only on a Secondary (e.g., an active CBT session or read-only mount).
4. **Live Migration Timeout (`auto_manage_dual_primary`)**: `make-available` with `auto_manage_dual_primary` now waits up to 60 seconds for the target to connect to the source and diskful peers and fails otherwise—preventing silent `StandAlone` migrations, but requiring KubeVirt/hypervisor callers to handle the 60s timeout cleanly.
5. **No Implicit Cache Growth**: Satellites no longer auto-grow `*cache` backing volumes when cache properties change; an explicit LINSTOR resize is now required (and resizing is prohibited while NVMe initiators or BCache devices are active/open).

---

## Relevance to `developing-today/code` (`fleet`, Homelab & Storage Stack)

| Target Environment | Concrete Impact & Next Step |
| :--- | :--- |
| **Talos Linux + Piraeus / LINSTOR (`fleet` & Threadripper Homelab)** | Directly resolves `udev`-free satellite pool I/O sizing (`#593`/`#604`), cuts ~6 MB of Netty dependencies from the K8s CRD controller, adds `linstor_resource_definition_tiebreaker_missing` alerting for 2-node+witness homelab clusters, and pairs with [DRBD 9 mainline Linux 7.5](./drbd-9-mainline-linux-75-for-next-dec-2026-and-talos-linstor-kmod-elimination-2026.md) and [Cozystack/Talos DRBD/ZFS lessons](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md). |
| **Incremental Backups (R2 / S3 / Off-site)** | Once satellites run DRBD `9.3.5` + `drbd-utils 9.36.2` + `linstor-server 1.36.0`, CBT sessions unlock backend-agnostic incremental block backups without relying on ZFS-only replication. |
| **Homelab Power-Outage Resilience** | Default H2 commit-sync protects standalone/homelab LINSTOR controllers running on H2 (or K8s CRD) against 30-second state loss during UPS/power events. |
| **XCP-ng 8.3 XOSTOR** | Track upstream Vates/XOSTOR adoption of `linstor-server 1.36.0` for the shared-pool split-brain fix, `qemu-img` parallel cloning, and `Cbt/Id` incremental VM backup integration. |
