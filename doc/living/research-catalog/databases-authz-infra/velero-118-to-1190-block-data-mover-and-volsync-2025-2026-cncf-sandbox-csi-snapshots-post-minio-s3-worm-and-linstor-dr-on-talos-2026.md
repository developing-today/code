# Velero v1.18–v1.19.0 (`velero-block`) & VolSync (2025–2026): CNCF Sandbox, CSI Block Data Movement, Post-MinIO S3 WORM Targets & LINSTOR/DRBD DR on Talos Kubernetes

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Status**: Researched (2026-12-26)
- **Refs**: `#20785`
- **Applies To**: `fleet`, `launchpad`, Talos Linux Kubernetes clusters, LINSTOR/Piraeus/DRBD storage, CloudNativePG, Cloudflare R2 / GCS / self-hosted S3 disaster recovery

## 1. Executive Summary

Resilient Kubernetes disaster recovery (DR) on Talos Linux splits cleanly across **three recovery planes** ([Nubenetes Kubernetes Backup & Migrations](https://nubenetes.com/kubernetes-backup-migrations/)):

1. **GitOps (`Argo CD` / `Flux`)** for stateless manifests, CRDs, and RBAC (`RPO = 0`).
2. **Cluster & Snapshot Backup (`Velero` `v1.19.0`, CNCF Sandbox, Apache-2.0)** for Kubernetes API objects and off-cluster CSI `VolumeSnapshot` durability (`snapshotMoveData: true`). On **November 23, 2026**, Velero (now hosted at [`velero-io/velero`](https://github.com/velero-io/velero)) shipped **`v1.19.0`**, introducing **`velero-block`**—a native **block data mover** for CSI snapshot data movement supporting block-level backup and restore for both **filesystem and raw block volumes**, with `parallel-blocks-upload` concurrency and `pkg/restore/inplace` ([velero-io/velero Releases](https://github.com/velero-io/velero/releases); [LWCN Week 49, Nov 30 – Dec 6, 2026](https://lwcn.dev/newsletter/2026-week-49/); [pkg.go.dev `velero/pkg/restore/inplace`](https://pkg.go.dev/github.com/velero-io/velero/pkg/restore/inplace)).
3. **Low-RPO Async PVC Replication (`VolSync`)** for continuous 5–15 minute RPO volume synchronization into standby ("Pilot Light") clusters or remote S3/R2 repositories via Kopia/Restic/Rclone movers.

Meanwhile, **`minio/minio` was formally archived on April 25, 2026** (after halting community binary releases in October 2025), forcing self-hosted Talos/homelab operators to re-evaluate S3 backup targets—especially **S3 Object Lock (WORM)** support for ransomware-resistant Kopia/Restic repositories ([Self-hosted S3 after MinIO, Apr 26, 2026](https://productimpossible.com/articles/self-hosted-s3-after-minio/)).

For `fleet` and homelab Talos clusters running **LINSTOR/DRBD** and **CloudNativePG**:

- Use **CloudNativePG's native WAL archiving** for PostgreSQL (never rely on generic filesystem snapshots for active Postgres clusters).
- Use **Velero `v1.19.0` (`velero-block` + `snapshotMoveData: true`)** for cluster-wide DR, raw block PVs (e.g., KubeVirt VM disks on LINSTOR), and scheduled off-cluster snapshots to an Object-Lock-capable store.
- Layer **VolSync** selectively on non-DB stateful PVCs needing 5–15 minute standby RPO across clusters.

## 2. Velero `v1.14` → `v1.19.0` Evolution (2024–2026)

Velero joined the **CNCF Sandbox** in 2026 and migrated upstream governance to [`velero-io/velero`](https://github.com/velero-io/velero) under Apache-2.0 ([velero-io/velero](https://github.com/velero-io/velero); [Nubenetes](https://nubenetes.com/kubernetes-backup-migrations/)).

| Release               | Date / Era     | Key Architectural Changes                                                                                                                                                                                                                                                                                                                                                                                                                   | Operational / Upgrade Impact                                                                                                                                    |
| --------------------- | -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `v1.14`               | 2024           | Merged the CSI plugin directly into the core Velero repository ([Artifact Hub `vmware-tanzu/velero`](https://artifacthub.io/packages/helm/vmware-tanzu/velero/12.0.0)).                                                                                                                                                                                                                                                                     | Existing deployments **must remove** the legacy CSI plugin `InitContainer` or Velero server fails to start due to duplicate plugin registration.                |
| `v1.15` → `v1.17`     | 2025           | Added ConfigMap-based per-repository maintenance job resource limits and node affinity; deprecated legacy `--maintenance-job-*` CLI flags (removed in `v1.17`) ([Artifact Hub](https://artifacthub.io/packages/helm/vmware-tanzu/velero/12.0.0)).                                                                                                                                                                                           | Prevents maintenance pods from OOM-killing small worker nodes or scheduling onto tainted control-plane nodes.                                                   |
| `v1.18.x` (`v1.18.5`) | 2026           | Stabilized `v1.18` line with Helm chart `12.2.6` (Dec 15, 2026) ([velero-io/velero Releases](https://github.com/velero-io/velero/releases); [Artifact Hub](https://artifacthub.io/packages/helm/vmware-tanzu/velero/12.0.0)).                                                                                                                                                                                                               | Baseline prior to block data mover rollout.                                                                                                                     |
| **`v1.19.0`**         | **2026-11-23** | Introduced **`velero-block`** block data mover for CSI snapshot data movement (both filesystem and raw block volumes), `parallel-blocks-upload` concurrency, and `pkg/restore/inplace`, paired with `velero-plugin-for-aws:v1.15.0` ([LWCN Week 49](https://lwcn.dev/newsletter/2026-week-49/); [velero-io/velero](https://github.com/velero-io/velero); [pkg.go.dev](https://pkg.go.dev/github.com/velero-io/velero/pkg/restore/inplace)). | Unlocks native off-cluster CSI block backup/restore for KubeVirt raw block volumes and LINSTOR/DRBD PVCs without falling back to file-level pod volume backups. |

### Why `velero-block` + `snapshotMoveData: true` Matters on LINSTOR & Talos

A local CSI `VolumeSnapshot` on LINSTOR/DRBD stays inside the same storage pool—it protects against accidental deletion, not rack/cluster loss or ransomware. Enabling `snapshotMoveData: true` in Velero streams snapshot data off-cluster into a remote object store; with **`velero-block` in `v1.19.0`**, that data movement now works at the **block level** for both `Filesystem` and `Block` volume modes rather than only walking mounted filesystems via Kopia file-level movers.

## 3. VolSync vs. Velero & LINSTOR Native Backups

| Dimension                      | Velero (`v1.19.0`)                                                                      | VolSync (`backube/volsync`)                                                                                                                                                                                                                                                                                           | LINSTOR `1.36.0` Native CBT Backups                                                    |
| ------------------------------ | --------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| Primary scope                  | Whole-cluster / namespace K8s API resources + CSI snapshots + off-cluster data movement | Per-PVC asynchronous replication (`ReplicationSource` / `ReplicationDestination`)                                                                                                                                                                                                                                     | Storage-layer DRBD Changed Block Tracking (CBT) incremental backups & snapshot cloning |
| Typical RPO                    | Hourly / daily scheduled backups                                                        | **5–15 minutes** for Pilot Light / standby clusters ([Nubenetes](https://nubenetes.com/kubernetes-backup-migrations/))                                                                                                                                                                                                | Storage-scheduled incremental S3/LINSTOR shipping                                      |
| Raw block volumes              | Supported via **`velero-block` (`v1.19.0`)**                                            | Depends on mover (Kopia/Restic target filesystem PVs; CSI snapshot copy)                                                                                                                                                                                                                                              | Native block-level DRBD/ZFS/LVM-thin CBT                                               |
| Talos / PSA friction           | `node-agent` DaemonSet requires careful hostPath/privileged scoping on immutable Talos  | Privileged movers require explicit namespace opt-in (e.g., `volsync.backube/privileged-movers="true"` on restricted PSA/OpenShift) ([Red Hat Docs](https://docs.redhat.com/pt/documentation/openshift_container_platform/4.12/pdf/backup_and_restore/OpenShift_Container_Platform-4.12-Backup_and_restore-en-US.pdf)) | Runs inside existing Piraeus/LINSTOR satellite pods; zero extra DaemonSet              |
| Best fit for `fleet` / homelab | Full cluster DR + raw block VM disks + compliance archives                              | Cross-cluster stateful PVC warm standby (non-Postgres workloads)                                                                                                                                                                                                                                                      | Fast storage-layer incremental shipping for LINSTOR-backed homelab volumes             |

## 4. Post-MinIO S3 Target Selection & WORM / Object Lock Caveats (2026)

Following the **April 25, 2026 archival of `minio/minio`** (after community binary builds halted in October 2025 and maintenance mode was declared in December 2025) ([Self-hosted S3 after MinIO, Apr 26, 2026](https://productimpossible.com/articles/self-hosted-s3-after-minio/)), backup target selection for Velero, VolSync, Kopia, and Restic requires checking **S3 Object Lock (WORM)** support explicitly:

- **Cloudflare R2 / GCS / AWS S3**: Preferred off-site DR tier for `fleet` and homelab so a local cluster compromise cannot erase backup buckets. Verify bucket-level retention/immutability policies before pointing Kopia/Velero repositories at them.
- **SeaweedFS (Apache-2.0)**: Supports S3 Object Lock and is the safest permissive self-hosted S3 choice for an on-LAN secondary backup target.
- **Garage / Versity**: **Garage does not currently support S3 Object Lock** and **Versity's support is partial**—do not rely on either for ransomware-immutable WORM backup vaults ([Self-hosted S3 after MinIO](https://productimpossible.com/articles/self-hosted-s3-after-minio/)).

## 5. Talos Kubernetes DR Blueprint for `fleet` & Homelab

1. **Separate Database WALs from Generic PVC Snapshots**: Keep CloudNativePG managing PostgreSQL basebackups and continuous WAL archiving to off-site object storage; exclude active CNPG data PVCs from Velero/VolSync schedules to avoid inconsistent crash-recovery states.
2. **Pin Velero `v1.19.0+` with `velero-block` & `snapshotMoveData: true`**: Remove any legacy CSI `InitContainer` definitions, configure per-repository maintenance ConfigMaps (`v1.15+`), and enable `velero-block` for LINSTOR/KubeVirt raw block volumes.
3. **Pair with Kubernetes CSI External Snapshotter `v8.x` (`v8.x` GA)**: Ensure Talos clusters run a current `external-snapshotter` with LINSTOR `VolumeSnapshotClass` configured before enabling Velero CSI data movement or VolSync `copyMethod: Snapshot`.
4. **Automate Restore Drills**: Treat backups without tested restores as unverified—periodically restore a non-production namespace from off-site S3/R2 into an ephemeral Talos cluster and verify both API objects and PVC checksums.

## 6. Cross-References in `doc/living/research-catalog/databases-authz-infra/`

- [LINSTOR 1.36.0 CBT Incremental DRBD Backups, Snapshot Cloning & `drbd-utils 9.36.2` (2026)](./linstor-1360-cbt-incremental-drbd-backups-snapshot-cloning-h2-durability-and-drbd-utils-9362-2026.md)
- [LINSTOR 1.35.2, DRBD 9.3.4 & Piraeus 2.11: Consistency Groups, QoS & RWX (2026)](./linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026.md)
- [CloudNativePG 1.28–1.30: Lease Failover, Image Catalog, DatabaseRole CRD & CVE-2026-44477 (2026)](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
- [Talos Linux 1.15 Post-Quantum CA (P-384 / ML-DSA) & CIS v2 Refresh (2026)](./talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh.md)
- [Rook Ceph 1.20–1.21.5: msgr2, RBD QoS, Automated OSD Replacement & Talos (2026)](./rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md)
- [Longhorn v1.8–v1.13: SPDK v2 Data Engine, Interrupt Mode & Talos Linux (2026)](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md)
- [Cozystack 1.7–1.8: blockstor-go, LINSTOR, Talm, Talos 1.14 DRBD/ZFS Gotchas & CNCF Incubation (2026)](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)

## 7. Primary Sources

- [velero-io/velero — GitHub Repository & `parallel-blocks-upload`](https://github.com/velero-io/velero)
- [velero-io/velero — Releases (`v1.18.5` & `v1.19.0`, Nov 23, 2026)](https://github.com/velero-io/velero/releases)
- [Last Week in Cloud Native — Week 49 (Nov 30 – Dec 6, 2026): Velero `v1.19.0` `velero-block`](https://lwcn.dev/newsletter/2026-week-49/)
- [pkg.go.dev — `github.com/velero-io/velero/pkg/restore/inplace` (`v1.19.0`, Nov 17, 2026)](https://pkg.go.dev/github.com/velero-io/velero/pkg/restore/inplace)
- [Artifact Hub — `vmware-tanzu/velero` Helm Chart (`12.0.0`–`12.2.6`, Dec 15, 2026)](https://artifacthub.io/packages/helm/vmware-tanzu/velero/12.0.0)
- [Nubenetes — Kubernetes Backup & Migrations (Velero + VolSync 3-Plane Architecture)](https://nubenetes.com/kubernetes-backup-migrations/)
- [Product Impossible — Self-Hosted S3 After MinIO: Lightweight Alternatives for 2026 (Apr 26, 2026)](https://productimpossible.com/articles/self-hosted-s3-after-minio/)
- [Red Hat Docs — VolSync Privileged Movers Namespace Annotation](https://docs.redhat.com/pt/documentation/openshift_container_platform/4.12/pdf/backup_and_restore/OpenShift_Container_Platform-4.12-Backup_and_restore-en-US.pdf)
