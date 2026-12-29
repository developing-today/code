# One-time archive of the retired Fleet Queue D1 shadow

This manual-only workflow archives exactly the old `fleet-queue-backup`
database to the existing restricted backup Drive. It doesn't write to
D1 or Turso, start a recurring backup, or delete the source.

1. Establish that legacy producers are retired and the database is not written
   during the logical export. Verify the fixed name and database UUID with the
   authorized Cloudflare account. Dispatch `fleet-queue-backup-retired-d1.yml`
   with the matching UUID as `confirm_database_id`; do not paste it in a public
   note. This UUID confirms the fixed source, it cannot select another database.
2. Confirm the run reports `FLEET_QUEUE_RETIRED_DRIVE_ARCHIVE_VERIFIED`.
   The snapshot and last-written manifest are in the restricted Drive backup
   folder under `fleet-queue/retired-d1-archives/<run id>-<attempt>`.
   This is separate from live queue freshness.
3. Confirm the private manifest's source UUID, table inventory and row-count
   evidence, especially both legacy sequence tables. The logical SQL export
   preserves these and the old mirror provenance; its own verification metadata
   uses a distinct table. Cloudflare-owned and SQLite system objects are excluded.
   Verify the archive SHA-256 and restore to private scratch SQLite before any
   separately authorized retirement; never run the dump against the live queue.

## Schedule registry

`fleet-queue-backup-retired-d1.yml` is intentionally `workflow_dispatch`-only
(non-scheduled). Active recurring Drive snapshots and freshness checks are
tracked under `fleet-queue-backup-d1.yml` on Surface 4 — and the retired
legacy laptop timers are recorded on Surface 2 — of
[`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
