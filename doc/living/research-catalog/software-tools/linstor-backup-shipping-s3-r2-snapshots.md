# LINSTOR Backup Shipping to S3 / Cloudflare R2 & Incremental Snapshot Replication

- **Status:** `r2` (Deep Dive)
- **Category:** `software-tool`
- **Lane:** `lane-4 (databases-authz-infra)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`linbit-linstor-drbd-reactor-nvme-of-ha.md`](linbit-linstor-drbd-reactor-nvme-of-ha.md), [`declarative-cf-turso-deploy.md`](../crosscutting/declarative-cf-turso-deploy.md)
- **Last Updated:** `2026-12-27`
- **Next Refresh:** `2027-03-27`

## 1. Executive Summary

LINSTOR's native **snapshot shipping** replicates thin-provisioned LVM (`thin-send-recv`) and ZFS (`zfs send`/`recv`) block-volume snapshots asynchronously to any S3-compatible object store—including **Cloudflare R2**—decoupling off-site disaster recovery (DR) from synchronous DRBD 9 write latency ([LINBIT Snapshot Shipping](https://linbit.com/blog/replicating-data-in-distributed-systems-by-using-snapshot-shipping-in-linstor/)). Pairing LINSTOR backup shipping with Cloudflare R2 gives **`Fleet`** bare-metal volumes zero-egress off-site DR at `$0.0185/GB-month` Standard storage (effective Jan 1, 2027 for new accounts; Mar 15, 2027 for existing PAYG; [Cloudflare Pricing](https://developers.cloudflare.com/workers/platform/pricing/)). However, production unattended operation requires solving two critical operational details: configuring **`--use-path-style`** for S3-compatible endpoints and handling **LINSTOR's master encryption passphrase lock** whenever the controller restarts ([LINBIT Storj DR Guide](https://kb.linbit.com/linstor/linstor-storj-remote-s3-storage-backup-guide/)).

## 2. Architecture, History & Evolution

- **HA vs. DR Separation**: LINSTOR orchestrates **DRBD 9** for continuous, real-time synchronous block replication (High Availability), but synchronous replication immediately propagates accidental `DROP TABLE` / filesystem corruption to all replicas. LINBIT integrated **snapshot shipping** directly into LINSTOR so administrators can schedule discrete, point-in-time incremental backups to either a remote LINSTOR cluster or an S3-compatible bucket from the same CLI/GUI without bolting on third-party backup agents ([LINBIT Snapshot Shipping](https://linbit.com/blog/replicating-data-in-distributed-systems-by-using-snapshot-shipping-in-linstor/)).
- **Storage-Layer Incremental Engines**:
  - **ZFS pools**: Streams native incremental `zfs send` / `zfs recv` snapshots.
  - **LVM-Thin pools**: Uses LINBIT's open-source **`thin-send-recv`** utility to stream only changed thin-pool blocks. Interrupted transfers leave the prior completed target snapshot intact ([LINBIT Snapshot Shipping](https://linbit.com/blog/replicating-data-in-distributed-systems-by-using-snapshot-shipping-in-linstor/)).

## 3. Mechanics, Protocols & State Models

### CLI Workflow: Passphrase, S3 Remote, Manual & Scheduled Shipping

1. **Initialize Controller Secret Encryption**: Because LINSTOR stores S3 access/secret keys encrypted inside its controller database, you must first initialize a master passphrase:
   ```bash
   linstor encryption create-passphrase
   ```
   After any controller reboot or upgrade, S3 remotes remain locked until unlocked via `linstor encryption enter-passphrase` (or the LINSTOR GUI padlock icon; [LINBIT Storj KB](https://kb.linbit.com/linstor/linstor-storj-remote-s3-storage-backup-guide/)).
2. **Register Cloudflare R2 as an S3 Remote**:
   ```bash
   linstor remote create s3 r2-dr \
     https://<account_id>.r2.cloudflarestorage.com \
     <bucket_name> auto <r2_access_key> <r2_secret_key> \
     --use-path-style
   ```
   Use `--use-path-style` so LINSTOR addresses `<endpoint>/<bucket>/...` rather than virtual-hosted `<bucket>.<endpoint>` DNS names ([LINSTOR User Guide](https://linbit.com/drbd-user-guide/linstor-guide-1_0-en/)). Verify with `linstor remote list --pastable`.
3. **Trigger & Schedule Incremental Backups**:
   - Manual backup: `linstor backup create r2-dr <resource-name>`.
   - Scheduled policies: Define recurring full/incremental cadence and retention policies using `linstor schedule create` and inspect active schedules with `linstor schedule list` ([LINSTOR User Guide](https://linbit.com/drbd-user-guide/linstor-guide-1_0-en/)).
4. **Cross-Cluster DR Restore**: Any off-site LINSTOR cluster configured with the same S3 remote definition can list and restore shipped backups directly into a fresh local resource ([LINBIT Storj KB](https://kb.linbit.com/linstor/linstor-storj-remote-s3-storage-backup-guide/)).

### DR Transport & Cost Trade-Off Comparison

| Mechanism                                | RPO / RTO Profile                                                       | Egress Cost on Restore (1 TB)                                       | Protects Against Logical Corruption?          | Operational Complexity                        |
| :--------------------------------------- | :---------------------------------------------------------------------- | :------------------------------------------------------------------ | :-------------------------------------------- | :-------------------------------------------- |
| **DRBD 9 Synchronous HA**                | RPO `0`; RTO seconds                                                    | `$0` (LAN)                                                          | **No** (corrupt writes replicate immediately) | Low inside local cluster                      |
| **LINSTOR -> Cloudflare R2 S3 Shipping** | RPO = schedule interval (e.g. 1–24h); RTO = WAN download + stream apply | **`$0` egress** (R2 Standard `$0.0185/GB-mo` starting Jan/Mar 2027) | **Yes** (point-in-time snapshots)             | Medium (passphrase unlock + schedule hygiene) |
| **LINSTOR -> AWS S3 Shipping**           | Same as R2                                                              | `~$90/TB` AWS internet egress                                       | **Yes**                                       | Low (native virtual-host S3)                  |
| **LINSTOR -> Remote LINSTOR Cluster**    | RPO = schedule interval; RTO minutes (warm DR)                          | `$0` (self-hosted WAN)                                              | **Yes**                                       | High (requires second bare-metal site)        |

_Pricing reference_: [Cloudflare Workers & R2 Pricing (Dec 20, 2026)](https://developers.cloudflare.com/workers/platform/pricing/) notes R2 Standard storage moving to `$0.0185/GB-month` on Jan 1, 2027 (`Mar 15, 2027` for existing PAYG), `10 GB-mo` free storage, `1M` Class A / `10M` Class B free ops, Class A `$4.50/M`, Class B `$0.36/M`, and `$0` egress.

## 4. Failure Modes & Operational Gotchas

1. **Silent Backup Halt After Controller Restart (Passphrase Lock)**: LINBIT explicitly warns that **if the LINSTOR controller restarts (reboot or upgrade), the master encryption passphrase must be re-entered** before LINSTOR can decrypt S3 credentials and ship scheduled backups ([LINBIT Storj Blog](https://linbit.com/blog/using-linstor-with-storj-s3-storage-for-disaster-recovery/); [LINBIT Storj KB](https://kb.linbit.com/linstor/linstor-storj-remote-s3-storage-backup-guide/)). While LINSTOR supports automated passphrase entry, LINBIT flags the security trade-off: storing the unlock secret on the same host weakens at-rest key isolation; in Kubernetes/Talos `Fleet` clusters, inject it via sealed external secrets/KMS rather than plaintext node files, and alert immediately on failed/locked scheduled backups.
2. **S3 Path-Style vs. Virtual-Host Mismatch on R2**: Omitting `--use-path-style` against `https://<account_id>.r2.cloudflarestorage.com` causes TLS certificate/DNS mismatches when LINSTOR prepends `<bucket>.` to the R2 endpoint ([LINSTOR User Guide](https://linbit.com/drbd-user-guide/linstor-guide-1_0-en/)).
3. **Incremental Chain Fragility & Pruning**: Deleting or corrupting a base full backup in R2 orphans dependent incremental snapshots; rely on LINSTOR's own retention/GC commands rather than raw R2 lifecycle rules to delete individual snapshot objects mid-chain.
4. **Class A Multipart Request Overhead**: Shipping many tiny volumes frequently increases R2 Class A (`PUT`/`CreateMultipartUpload`/`UploadPart`) operations (`$4.50/M` beyond `1M/mo` free). Keep R2 Standard (not Infrequent Access, which doubles Class A to `$9.00/M` and adds `$0.01/GB` retrieval) for active incremental schedules.
5. **Credential Leakage in Shell History**: Passing `$secret_key` inline on the CLI records R2 credentials in shell history; omit the secret argument to enter it interactively or pass via scoped automation and scrub shell history ([LINBIT Storj KB](https://kb.linbit.com/linstor/linstor-storj-remote-s3-storage-backup-guide/)).

## 5. Benchmarks, Sizing & Cross-Platform Implications

- **Server-Only Infrastructure Layer**: LINSTOR + DRBD 9 + ZFS/LVM-thin runs strictly on Linux bare-metal/VM storage nodes (`x86_64`/`aarch64`, e.g., Talos/Incus/Proxmox homelab nodes)—there is no Wasm or Android runtime footprint.
- **RTO / Bandwidth Planning**: Because R2 charges `$0` egress, full DR restore drills are financially free to run regularly; restore wall-clock RTO is bounded by site WAN download throughput and local ZFS/LVM-thin `recv` write IOPS rather than cloud egress fees.

## 6. Epistemic Boundary: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - LINSTOR ships incremental snapshots via `zfs send`/`recv` (ZFS) and LINBIT's open-source `thin-send-recv` (LVM-thin) to remote LINSTOR clusters or S3-compatible buckets using `linstor remote create s3` (supporting `--use-path-style`), `linstor backup create`, and `linstor schedule list` ([LINBIT Snapshot Shipping](https://linbit.com/blog/replicating-data-in-distributed-systems-by-using-snapshot-shipping-in-linstor/); [LINSTOR User Guide](https://linbit.com/drbd-user-guide/linstor-guide-1_0-en/)).
  - LINSTOR encrypts S3 credentials using `linstor encryption create-passphrase` and requires re-entering the passphrase after controller restarts unless automated ([LINBIT Storj KB](https://kb.linbit.com/linstor/linstor-storj-remote-s3-storage-backup-guide/)).
  - Cloudflare R2 offers `$0` egress, `10 GB-mo` free storage, and Standard storage at `$0.0185/GB-month` effective Jan 1, 2027 (Mar 15, 2027 for existing PAYG; [Cloudflare Pricing](https://developers.cloudflare.com/workers/platform/pricing/)).
- **Vendor / Author Claims**:
  - LINBIT positions unified CLI/GUI snapshot shipping as eliminating third-party DR integration complexity compared to separate backup tools ([LINBIT Snapshot Shipping](https://linbit.com/blog/replicating-data-in-distributed-systems-by-using-snapshot-shipping-in-linstor/)).
- **Speculation / Open Validation**:
  - Exact Cloudflare R2 multipart part-size behavior for >500 GiB LINSTOR volumes and measured restore RTO (MB/s) on our homelab WAN link require a live test drill on a non-production `Fleet` LINSTOR volume.

## 7. Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Fleet` (Homelab & Bare-Metal Storage DR)**: **Pair local DRBD 9 HA (`linbit-linstor-drbd-reactor-nvme-of-ha.md`) with scheduled LINSTOR S3 snapshot shipping to Cloudflare R2** (`--use-path-style`, R2 Standard tier) to protect stateful `Fleet` volumes (PostgreSQL, Attic metadata, self-hosted services) against logical corruption and full-site loss at `$0` restore egress. Add controller-restart unlock monitoring so backups never silently stall after node reboots.
- **`Super` & `id`**: Protects self-hosted `Super` databases and `id` relay/storage volumes running on `Fleet` without adding per-app backup cron scripts; `Launchpad` and `Roc` have no direct dependency on LINSTOR block storage.

## 8. Primary Citations

1. [LINBIT Blog — Controlling Data Replication with Snapshot Shipping Using LINSTOR (Nov 25, 2024)](https://linbit.com/blog/replicating-data-in-distributed-systems-by-using-snapshot-shipping-in-linstor/)
2. [LINBIT Blog — Using LINSTOR with Storj S3 Storage for Disaster Recovery (May 16, 2025)](https://linbit.com/blog/using-linstor-with-storj-s3-storage-for-disaster-recovery/)
3. [LINBIT Knowledge Base — Using LINSTOR with Storj for Disaster Recovery (CLI & Passphrase Guide, Apr 7, 2025)](https://kb.linbit.com/linstor/linstor-storj-remote-s3-storage-backup-guide/)
4. [LINBIT — LINSTOR User Guide 1.0 (`--use-path-style` & `linstor schedule list`, Nov 24, 2026)](https://linbit.com/drbd-user-guide/linstor-guide-1_0-en/)
5. [Cloudflare Developer Docs — Workers & R2 Platform Pricing (Dec 20, 2026)](https://developers.cloudflare.com/workers/platform/pricing/)
