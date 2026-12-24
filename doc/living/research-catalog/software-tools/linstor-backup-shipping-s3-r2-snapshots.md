# LINSTOR Backup Shipping to S3 / Cloudflare R2 & Incremental Snapshot Replication

- **Status:** `Starter Draft — Pending Dedicated Research Run (r1)`
- **Category:** `software-tool`
- **Lane:** `lane-4 (databases-authz-infra)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`linbit-linstor-drbd-reactor-nvme-of-ha.md`](linbit-linstor-drbd-reactor-nvme-of-ha.md), [`declarative-cf-turso-deploy.md`](../crosscutting/declarative-cf-turso-deploy.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

LINSTOR includes native **snapshot shipping** to replicate block-volume snapshots asynchronously either to a remote LINSTOR cluster or to any S3-compatible object store (AWS S3, Cloudflare R2, Storj, SeaweedFS). Unlike synchronous DRBD 9 replication, snapshot shipping decouples disaster recovery from active-volume I/O latency and protects against logical corruption or full-site loss ([LINBIT Snapshot Shipping](https://linbit.com/blog/replicating-data-in-distributed-systems-by-using-snapshot-shipping-in-linstor/)).

## 2. Architecture / Mechanics (Starter Summary)

- **Incremental transport**: Uses `zfs send`/`recv` for ZFS storage pools and LINBIT's open-source `thin-send-recv` utility for thin-provisioned LVM pools. Interrupted transfers leave the prior target snapshot intact.
- **CLI workflow**: Define a target via `linstor remote create s3 <name> <endpoint> <bucket> <region> <access_key> <secret_key>` and ship via `linstor backup create <remote> <resource>` ([LINBIT Snapshot Shipping](https://linbit.com/blog/replicating-data-in-distributed-systems-by-using-snapshot-shipping-in-linstor/)).
- **Pending deep research**: Scheduled backup policies (`linstor backup-shipping schedule`), Cloudflare R2 S3-API compatibility edge cases (multipart upload limits, path-style vs. virtual-host style), restore-time RTO benchmarks, and automating LINSTOR master passphrase unlock after controller restarts ([LINBIT Storj DR Guide](https://linbit.com/blog/using-linstor-with-storj-s3-storage-for-disaster-recovery/)).

## 3. Related Entities & Relevance to `developing-today/code`

- Pairs directly with [`linbit-linstor-drbd-reactor-nvme-of-ha.md`](linbit-linstor-drbd-reactor-nvme-of-ha.md) to give `Fleet` bare-metal volumes zero-egress off-site DR backups in Cloudflare R2.

## 4. Primary Citations & Links

- [Controlling Data Replication with Snapshot Shipping Using LINSTOR — LINBIT](https://linbit.com/blog/replicating-data-in-distributed-systems-by-using-snapshot-shipping-in-linstor/)
- [Using LINSTOR with Storj S3 Storage for Disaster Recovery — LINBIT](https://linbit.com/blog/using-linstor-with-storj-s3-storage-for-disaster-recovery/)
