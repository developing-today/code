# LINBIT / DRBD / LINSTOR Q4 2026 Roadmap: RDMA Ring Buffer, Changed Block Tracking, Security Hardening & Open-Source AuthZ Release Baseline

**Last verified:** 2027-01-01
**Lane:** Research Library Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b235-v1`)
**Repository base:** `bbea001f59a626d1c80e8aeb1e63fdb17d5720d5`
**Scope:** Strictly additive catalog entry capturing LINBIT's Q4 2026 released, in-development, and planned DRBD/LINSTOR/Kubernetes roadmap items—centered on the Nov 2026 RDMA ring buffer transport and DRBD changed block tracking (CBT) metadata bitmap, plus June 2026 LINSTOR controller security hardening and 800 Gbit/s-oriented planned items—alongside a Dec 27, 2026 open-source AuthZ release baseline snapshot.

## Why This Additive Entry Exists

Existing catalog files cover [LINSTOR 1.36.0 CBT & incremental DRBD backups](linstor-1360-cbt-incremental-drbd-backups-snapshot-cloning-h2-durability-and-drbd-utils-9362-2026.md), [DRBD 9.3.5 variable bitmap granularity & WinDRBD 1.2.15](drbd-935-variable-bitmap-granularity-resync-without-replication-cbt-and-windrbd-1215-dec-2026-linbit-sds-for-talos-linstor-and-homelab-2026.md), and [DRBD 9 mainline Linux 7.5 for-next](drbd-9-mainline-linux-75-for-next-dec-2026-and-talos-linstor-kmod-elimination-2026.md), but do not capture the full **LINBIT Software Roadmap** release timeline (including the Nov 2026 **RDMA ring buffer** shift from send/receive verbs to `rdma-write`, the **controller API Bearer token** and `systemd DynamicUser` hardening, and the **planned 2027 items** such as `Zero-copy-receive`, `Site awareness`, `Region activity log`, and `Satellite runtime privileges`).

## LINBIT Software Roadmap Snapshot (Q4 2026)

Source: [LINBIT Software Roadmap](https://linbit.com/software-roadmap/) (30 tracked items: 11 released, 7 in development, 12 planned; also referenced in the [LINBIT Community Meeting — December 2026](https://www.youtube.com/watch?v=znFcOjKfAd0), Dec 10, 2026, which previewed `DRBDmon` for Windows).

### Released (Mar–Nov 2026)

| Date         | Product    | Feature                            | Architectural Summary & Operational Impact                                                                                                                                                                                |
| ------------ | ---------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Nov 2026** | DRBD       | **RDMA ring buffer**               | Replaces `send`/`receive` verbs with a receiver-side ring buffer where the sender injects payload via `rdma-write`, cutting receive-side verb scheduling overhead for high-throughput replication.                        |
| **Nov 2026** | DRBD       | **Changed block tracking**         | Stores a per-volume tracking bitmap in DRBD metadata captured atomically with each snapshot. Backup tools copy only changed blocks without retaining the previous snapshot until the next backup, on any backing storage. |
| **Nov 2026** | OpenNebula | **Interactive backups with CBT**   | Adds a `linstor` exporter for OpenNebula Backup Exporter (`OneBEX`) so incremental backups export only changed blocks and full backups skip unwritten blocks.                                                             |
| **Sep 2026** | Kubernetes | **Shared storage in Kubernetes**   | Enables LVM pools backed by shared storage (e.g., SAN) in the CSI driver and Operator, optionally deferring to an external lock manager.                                                                                  |
| **Aug 2026** | LINSTOR    | **Improve shared storage support** | Makes `make-available` attach/detach a single symmetric operation (including on shared storage) and adds snapshot support to the LVM (thick) driver.                                                                      |
| **Aug 2026** | Kubernetes | **CSI consistency groups**         | Extends the CSI driver from single-volume DRBD resources to multi-volume DRBD resources exposing write-after-write consistency groups.                                                                                    |
| **Jul 2026** | GUI        | **drbd-reactor**                   | Exposes `drbd-reactor` configuration editing in the GUI with typed resource-agent parameter validation.                                                                                                                   |
| **Jun 2026** | LINSTOR    | **Controller API token security**  | Secures previously unauthenticated LINSTOR controller API requests behind an HTTP Bearer token over HTTPS.                                                                                                                |
| **Jun 2026** | LINSTOR    | **Controller runtime privileges**  | Moves the LINSTOR controller off `root` to an unprivileged account via `systemd`'s `DynamicUser`.                                                                                                                         |
| **Mar 2026** | WinDRBD    | **LINBIT SDS for Windows**         | Ships WinDRBD, `drbd-reactor`, LINSTOR, and LINSTOR GUI for Windows with MS SQL Server and SMB resource agents.                                                                                                           |
| **Mar 2026** | DRBD       | **Streaming I/O**                  | Allocates larger compound-page buffers to improve large sequential I/O patterns alongside DRBD's traditional small-block random I/O tuning.                                                                               |

### In Development (7 Items)

- **LINSTOR `Witness as a Service`:** Cloud-based on-demand diskless witness/tie-breaker nodes for two-node physical clusters using DRBD Quorum instead of STONITH fencing.
- **LINSTOR `Events and Alerts`:** Structured event API replacing log-only event visibility (complementing existing error reports) for GUI/monitoring consumption.
- **LINSTOR `Changed block tracking API`:** Reports changed blocks between two snapshots or allocated blocks in a single snapshot; uses DRBD CBT when available so prior backup snapshots need not stay pinned.
- **Kubernetes `CSI changed block tracking`:** Implements the CSI `SnapshotMetadata` service backed by LINSTOR's CBT API for incremental PersistentVolume backups.
- **OpenStack `Cinder changed block tracking`:** Implements `os-list_changed_blocks` against LINSTOR's CBT API.
- **CloudStack `Backups with changed block tracking`:** Integrates LINSTOR CBT into the NAS backup plugin and Veeam KVM integration.
- **CloudStack `Hyper-V support`:** Extends CloudStack's LINSTOR driver to Hyper-V hosts running LINBIT SDS for Windows / WinDRBD.

### Planned (Key Homelab / Fleet Items)

- **DRBD `Zero-copy-receive`:** Further reduces receive-path CPU usage with 800 Gbit/s Ethernet hardware explicitly cited as the target envelope.
- **DRBD `Site awareness`:** Adds daisy-chained cross-site replication so a primary transmits writes once to a remote site relay node, which fans out to local replicas at that site.
- **DRBD `Region activity log` & `Activity log tuning`:** Variable-size hot-region tracking (independent bounds on region count and total size) plus idle-extent deactivation and usage metrics to shrink post-crash resyncs on mostly idle nodes.
- **DRBD `Improve HDD support`:** Triggers bad-sector reallocation via write-back from a healthy replica instead of detaching immediately on a read error.
- **DRBD `Changed block tracking on shared storage`:** Places a single-copy DRBD metadata device atop shared LUN/LVM volumes so CBT survives live migrations without forcing a full backup.
- **LINSTOR `Satellite runtime privileges`:** Moves LINSTOR satellite off `root` to a dedicated unprivileged user with narrowly confined `sudo` entries (matching the controller `DynamicUser` work from June 2026).
- **LINSTOR `Balance Resources` & `Improve Scalability`:** Optional heuristic-driven background replica rebalancing (create new, resync, remove old) and mitigation of bottlenecks beyond 100s of nodes / 10,000s of resources.
- **Hypervisor `Consistency groups`:** Multi-volume DRBD resources grouping all disks of a VM for crash-consistent snapshots across CloudStack, OpenNebula, Proxmox, and OpenStack.

## Design Trade-Offs & Relevance to `developing-today/code`

1. **Two-node homelab / Threadripper clusters:** `Witness as a Service` directly targets the STONITH-avoidance problem documented in [DRBD 9.3.5 quorum, split-brain, and NVMe/TCP benchmarks](drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md) and [Pacemaker 3.0.4 & Corosync 3.1.10](pacemaker-30-to-304-and-corosync-3110-2025-2026-knet-cve-2026-35091-81666-10649-sbd-fencing-and-drbd-reactor-vs-talos-linstor-for-fleet-and-homelab-2026.md). A self-hosted cloud witness (e.g., minimal diskless tie-breaker VM on GCP or a small third site) mirrors the same topology without vendor lock-in.
2. **Incremental backups without snapshot pinning:** DRBD CBT plus the in-development Kubernetes CSI `SnapshotMetadata` integration pairs cleanly with [Velero 1.19 & VolSync CSI snapshots](velero-118-to-1190-block-data-mover-and-volsync-2025-2026-cncf-sandbox-csi-snapshots-post-minio-s3-worm-and-linstor-dr-on-talos-2026.md) and reduces thin-pool metadata pressure on Talos + LINSTOR nodes.
3. **Security posture gap remains asymmetric:** Controller API Bearer token auth and `DynamicUser` shipped in June 2026, while **satellite** privilege separation is still _Planned_. Continue isolating LINSTOR satellite control ports and enforcing mTLS/Bearer auth on controller endpoints (compare [LINSTOR 1.35.0–1.35.3 TLS cert rotation & hardening](linstor-1350-to-1353-and-piraeus-operator-211-shared-lvm-lvmlockd-thick-snapshots-tls-cert-rotation-and-split-brain-hardening-for-talos-and-xostor-2026.md)).
4. **Fact vs. roadmap distinction:** The 11 _Released_ rows reflect shipped features as of LINBIT's roadmap page; the 7 _In development_ and 12 _Planned_ rows carry no guaranteed delivery dates and should not be assumed GA when scheduling Talos/XOSTOR upgrades.

## Dec 27, 2026 Open-Source AuthZ Release Baseline

Source: [Open Source Authorization Service: 7 Tools Compared](https://startwithidentity.com/articles/top-7-open-source-authorization-tools/) (verified Dec 27, 2026).

For cross-reference with existing deep dives ([SpiceDB 1.57.2 & 1.58.0](spicedb-1572-and-1580-dec-2026-ghsa-4342-cache-collision-signal-query-planner-batched-lookup-and-pg-crdb-hardening-for-fleet-and-id-2026.md), [Oso Cloud & Polar Oct 2026 archive/Tiny acquisition](oso-cloud-and-polar-oct-2026-tiny-acquisition-temporal-team-move-cell-sqlite-kafka-local-sql-filtering-and-vs-spicedb-openfga-cedar-cerbos-for-fleet-and-id-2026.md), [Aserto Topaz v0.33.32](aserto-topaz-v03332-2025-2026-post-aserto-oss-monorepo-opa-v1232-boltdb-rebac-authzen-10-and-vs-spicedb-openfga-oso-cedar-for-fleet-and-id-2026.md)):

- **OpenFGA:** `1.23.1` (Dec 10, 2026, Apache 2.0, CNCF Incubating)
- **SpiceDB (AuthZed):** `1.58.0` (Dec 14, 2026, Apache 2.0; audit logging, security embargo, and AuthZed Materialize GA remain commercial/Dedicated-only)
- **OPA:** `1.23.3` (Dec 16, 2026, Apache 2.0, CNCF Graduated; Styra DAS commercial support status remains unaddressed since Aug 2025)
- **Cedar:** `4.16.0` (Dec 16, 2026, Apache 2.0, CNCF Sandbox; Rust engine with Go/Java/Wasm bindings)
- **Casbin (Go):** `3.12.0` (Dec 13, 2026, Apache 2.0, Apache Incubator since Feb 2026)
- **Cerbos:** `0.58.0` (Nov 23, 2026, Apache 2.0; stateless YAML ABAC/RBAC)
- **Ory Keto:** `26.2.0` (Mar 20, 2026 — no OSS release through Dec 27, 2026)
- **Permify:** `1.7.6` (Nov 5, 2026, AGPL-3.0; part of FusionAuth)
- **Oso OSS:** Archived Oct 22, 2026 (closed hosted Oso Cloud acquired by Tiny)

## Related Catalog Entries

- [LINSTOR 1.36.0 CBT, incremental DRBD backups & drbd-utils 9.36.2](linstor-1360-cbt-incremental-drbd-backups-snapshot-cloning-h2-durability-and-drbd-utils-9362-2026.md)
- [DRBD 9.3.5 variable bitmap granularity, CBT & WinDRBD 1.2.15](drbd-935-variable-bitmap-granularity-resync-without-replication-cbt-and-windrbd-1215-dec-2026-linbit-sds-for-talos-linstor-and-homelab-2026.md)
- [DRBD 9 mainline Linux 7.5 for-next & Talos LINSTOR kmod elimination](drbd-9-mainline-linux-75-for-next-dec-2026-and-talos-linstor-kmod-elimination-2026.md)
- [DRBD 9.3.5 quorum, split-brain & NVMe/TCP benchmarks](drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)
- [LINSTOR 1.35.0–1.35.3 TLS cert rotation & split-brain hardening](linstor-1350-to-1353-and-piraeus-operator-211-shared-lvm-lvmlockd-thick-snapshots-tls-cert-rotation-and-split-brain-hardening-for-talos-and-xostor-2026.md)
- [Velero 1.19 & VolSync CSI snapshots on Talos](velero-118-to-1190-block-data-mover-and-volsync-2025-2026-cncf-sandbox-csi-snapshots-post-minio-s3-worm-and-linstor-dr-on-talos-2026.md)
- [Pacemaker 3.0.4, Corosync 3.1.10 & drbd-reactor vs Talos LINSTOR](pacemaker-30-to-304-and-corosync-3110-2025-2026-knet-cve-2026-35091-81666-10649-sbd-fencing-and-drbd-reactor-vs-talos-linstor-for-fleet-and-homelab-2026.md)
- [SpiceDB 1.57.2 & 1.58.0 Dec 2026 hardening](spicedb-1572-and-1580-dec-2026-ghsa-4342-cache-collision-signal-query-planner-batched-lookup-and-pg-crdb-hardening-for-fleet-and-id-2026.md)
- [Oso Cloud & Polar Oct 2026 Tiny acquisition](oso-cloud-and-polar-oct-2026-tiny-acquisition-temporal-team-move-cell-sqlite-kafka-local-sql-filtering-and-vs-spicedb-openfga-cedar-cerbos-for-fleet-and-id-2026.md)

## Follow-Up Queue

1. **DRBD `RDMA ring buffer` latency/CPU benchmarks:** Watch for published RDMA `rdma-write` vs. `send`/`receive` verb benchmarks on 100/200/400 GbE links once LINBIT publishes post-Nov 2026 numbers.
2. **Kubernetes CSI `SnapshotMetadata` alpha/beta support:** Track when Piraeus Operator / LINBIT CSI ships LINSTOR CBT integration end-to-end.
3. **Cedar `4.16.0` & OPA `1.23.3` delta check:** Verify whether Cedar `4.16.0` or OPA `1.23.3` introduce breaking schema/Wasm changes relative to existing catalog entries (`v4.12` / `v1.23.2`).
