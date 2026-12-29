# PostgreSQL `vacuumlo` -- Removing Orphaned Large Objects

- **Track / Cells**: Track H (`H442`, `H443`, `H444`)
- **Batch**: `21513-b335` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.postgresql.org/docs/current/vacuumlo.html

## 1. Purpose and Detection Mechanism

`vacuumlo` is a PostgreSQL contrib client utility that scans one or more databases for orphaned Large Objects (LOs / BLOBs) that are no longer referenced by any `oid` or `lo` column across user tables, and removes them.

- It builds a temporary table of all existing large objects, eliminates OIDs referenced by columns of type `oid` or `lo` (noting that domains over those types are NOT scanned), and unlinks the remaining unreferenced entries.
- Often paired as a periodic backstop with the `lo` extension's `lo_manage` trigger, because `DROP TABLE` and `TRUNCATE` bypass row-level triggers and can still leave orphaned LOs behind.

## 2. Transaction Batching and Lock Safety

- **`-l limit` / `--limit=limit`** (default `1000`): Caps how many large objects are removed per transaction. Because PostgreSQL acquires a lock for each LO removed, deleting too many LOs in a single transaction can exhaust `max_locks_per_transaction`. Passing `-l 0` forces all removals into a single transaction.
- **`-n` / `--dry-run`**: Reports which orphaned large objects would be removed without modifying the database.
- **`-v` / `--verbose`**: Prints detailed progress messages during scan and unlink phases.

## 3. Connection Flags and Environment

- Standard libpq connection options (`-h host`, `-p port`, `-U username`) and environment variables (`PGHOST`, `PGPORT`, `PGUSER`, `PG_COLOR`).
- `-w` / `--no-password`: Never prompt interactively (fail immediately if password auth is required and no `.pgpass` entry exists), suitable for automated cron/batch jobs.
- `-W` / `--password`: Prompt for a password up front to avoid an extra failed initial connection attempt.
