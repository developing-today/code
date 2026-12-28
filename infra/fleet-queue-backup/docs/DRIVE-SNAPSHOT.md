# Fleet Queue Drive snapshot and freshness (#32787)

This manually gated proof writes no rows to D1 or Turso. It reads the live queue through the existing logical exporter rather than using the native D1 export endpoint that can temporarily block the live database. As with the logical mirror, this is a per-table export of a moving source, not a transactional point-in-time snapshot. Retain D1 Time Travel for in-place recovery when an exact point is needed.

Dispatch the existing [fleet-queue D1 backup workflow](../../../.github/workflows/fleet-queue-backup-d1.yml) (tracked on Surface 4 of [`../../../doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) at `15 2 * * *` and `45 10,16,22 * * *` UTC plus `workflow_dispatch`) with both `verify_only=true` and `drive_snapshot=true` against the reviewed ref. The former also protects against unwanted imports if the workflow is evaluated without the new input. The 02:15 UTC scheduled slot publishes a Drive snapshot when the newest committed snapshot is at least 23 hours old. This prevents a delayed daily run from repeating a recent manual or catch-up backup. The other scheduled slots check committed snapshot metadata and, at 26 hours, can catch up for a missed daily run. Catch-up first checks the overdue archive's actual contents (legacy archive hash, or a delta readback and scratch restore) and refuses to publish if any part fails. An absent or unreadable commit never authorizes an automatic backup. The default manual invocation only checks freshness; bootstrap or intentional repair uses both explicit manual flags. The existing D1 and Turso copies are not deleted.

The bundle is stored in the existing dedicated backup Drive, subdirectory `fleet-queue/d1-snapshots/<run id>-<attempt>`. The archive contains SQL and can hold private work data; never attach it to a public CI run. The committed marker is `verified.json`, written only after the gzip passed a disposable SQLite restore and Drive download verification. A folder with only the gzip is an incomplete attempt. Check the SHA-256 in the manifest before use, and restore to a fresh scratch SQLite instance before any recovery write. The SQL dump and the manifest retain full table counts but no separate public task data.

The first real Drive proof, run 52104725129 on commit a7b71fe0, restored 48 tables (1,321,871 rows), then verified the 94,452,698-byte file by downloading and hashing it. Its legacy D1 export job was skipped. The scheduled workflow does not import to D1 or Turso. An interrupted upload without a commit manifest does not count as fresh; the newest committed backup must be within 32 hours and its Drive file size must agree with the manifest. Keep recovery artifacts intact; retention is a separate decision. No R2 cold copy.

## Format 2: incremental Drive publication

The source remains a full, read-only logical export because event history,
updated rows, deletions and schema changes must all restore without depending
on a brittle D1 query watermark. Drive now receives only the missing chunks.
Use the same workflow inputs for a manual run. The first incremental run
seeds the chunk store and necessarily uploads a full baseline.

Each format-2 snapshot has a separately committed immutable manifest in the
same run folder. It lists the ordered, SHA-256-addressed gzip chunks from
`fleet-queue/d1-snapshots/delta-chunks-v2`; unchanged chunks are reused across
runs. The publish job downloads and hashes every referenced chunk and restores
the reconstructed SQL to fresh SQLite before writing the manifest. The
low-cost freshness check verifies that every referenced Drive chunk exists
and matches its component size, not that the SQL was re-downloaded each time.
Do not remove individual chunks or introduce retention without tracing every
surviving manifest (including older snapshots). Format 1 stays recoverable.

For a format-2 scratch restore, use the approved private rclone remote, a
fresh local path on an authorized machine, and the explicit run directory:

```sh
python3 infra/fleet-queue-backup/bin/queue_drive_delta.py reconstruct \
  'gdrive:R2 Migration (2026-12-21)/supabase-backups/fleet-queue/d1-snapshots' \
  '<run id>-<attempt>' /private/path/queue.sql.gz
```

The output is published only after whole-SQL digest, SQLite integrity,
foreign keys, and emitted row counts pass. No restoration command writes to
D1 or Turso. A successful source merge alone is not a live restore receipt.
