# Runbook: PostgreSQL logical backup with pg_dump -Fd -j and synchronized snapshots (#27231)

Companion to the research supplement in this directory. Scope: logical
(per-database) backups with parallel directory-format dumps, section
splits, snapshot-aligned dumps for logical-replication bootstrap, and
scheduling around DDL. Physical backup / PITR is out of scope; a
logical dump is not a substitute for it.

## Why directory format

- `-Fd` (directory) is the only format `pg_dump -j N` can parallelize
  and the only one `pg_restore -j N` can restore in parallel. Custom
  format (`-Fc`) is single-stream both ways.
- The directory holds one file per table/blob plus `toc.dat`; it can
  be copied, rsynced incrementally, and inspected with
  `pg_restore -l`. Treat the whole directory as one artifact: never
  prune files inside it, and publish it by renaming a completed
  staging directory, never by dumping into the live path.
- Compression is per-file (`--compress`); parallel dump plus
  compression is CPU-bound on both ends. Measure before raising `-j`
  past the core count of the weaker side.

## Baseline command

```sh
pg_dump -Fd -j 4 --compress=6 \
  --file=/backups/staging/app-$(date -u +%Y%m%dT%H%M%SZ) \
  --dbname='postgresql://backup@db.internal/app?sslmode=verify-full'
```

Rules:

- Run as a dedicated backup role with read access to every object
  (`pg_read_all_data` plus sequence access via membership, or a
  superuser-equivalent only where RLS must be bypassed -- record which
  and why; row-security policies otherwise silently filter rows).
- `-j` workers each open their own connection; the server needs
  `max_connections` headroom and the dump holds one snapshot for the
  whole run, so long dumps pin vacuum. Watch `pg_stat_activity` for
  the dump's `backend_xmin` age; abort and reschedule rather than let
  it bloat a hot table.
- Exit status is the contract: a non-zero `pg_dump` leaves a partial
  directory that must be deleted, never renamed into place.

## Section splits

`--section=pre-data|data|post-data` (repeatable) splits schema,
table data, and indexes/constraints/triggers:

- Restore order is always pre-data, then data, then post-data.
  Building indexes after data load is the main restore-speed lever;
  `pg_restore -j` parallelizes post-data index builds too.
- A pre-data-only dump is the cheap schema snapshot for diffing
  migrations; it is not a backup.
- Splitting one dump into three runs takes three snapshots and is
  NOT internally consistent. For one consistent artifact, dump once
  whole and select sections at restore time
  (`pg_restore --section=...`), which the directory format supports.

## Synchronized snapshots (logical replication bootstrap)

To seed a logical-replication subscriber, the dump must align with a
replication slot's consistent point:

1. Create the slot first and export its snapshot: creating a logical
   slot via the replication protocol returns `snapshot_name`; from
   SQL, use `pg_export_snapshot()` inside a `REPEATABLE READ`
   transaction held open for the dump's duration.
2. Dump with that snapshot: `pg_dump --snapshot=<name> -Fd -j 4 ...`.
   Every worker then reads the same MVCC snapshot the slot will
   stream changes after, so no row is both dumped and replayed, and
   none is neither.
3. Record slot name, snapshot, dump directory, and the slot's
   `restart_lsn` together in the backup manifest. A dump whose slot
   was dropped before the subscriber caught up is a plain backup,
   not a bootstrap seed -- label it so.
4. The exported snapshot dies with its transaction; if the holding
   session drops mid-dump, discard the dump and restart from step 1.

## Scheduling around DDL

- `pg_dump` takes `ACCESS SHARE` locks; DDL needing `ACCESS
  EXCLUSIVE` (most `ALTER TABLE`, non-concurrent index builds) waits
  behind it, and everything queues behind the DDL. Schedule dumps
  outside migration windows, and set a short `lock_timeout` on
  migrations so they fail fast instead of forming a lock queue.
- Schema changes during a dump can make it fail outright
  ("cache lookup failed" family). A failed dump during a deploy is
  expected behaviour, not corruption: re-run after the migration.
- Large-object and extension data ride along; globals (roles,
  tablespaces) do not -- pair with `pg_dumpall --globals-only` on
  the same schedule (see the pg_dumpall supplement).

## Restore drill (the backup is the drill, not the dump)

Quarterly, and after any pg_dump version change:

1. `pg_restore -l <dir>` sanity: expected table count, no missing
   sections.
2. Restore into a scratch cluster of the same major version with
   `pg_restore -Fd -j 4 --exit-on-error -d scratch <dir>`; record
   wall time -- that is the real RTO input.
3. Spot-check row counts and one sequence value against the source
   manifest; verify post-data objects (indexes valid, constraints
   validated, triggers enabled).
4. Log drill date, dump used, duration, and checker in the backup
   manifest. A backup set with no drill inside 90 days is reported
   as unverified, however green the dump job looks.

## Divergence check

Existing `pg_dump` uses in this repo are one-off migration/cutover
scripts (e.g. `pm-stack/scripts/kaneo-cutover.sh`) and restore
verification helpers (`scripts/fleet/restore-row-count-diff.sh`),
not a scheduled parallel directory-format backup job. This runbook
binds the first such job; when it lands, update this file in the
same PR.
