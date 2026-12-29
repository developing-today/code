# PostgreSQL `pg_restore`: Parallel Jobs (`-j`), Sectioned Restores, TOC Filtering, and Atomicity Constraints

- **Track / Cells**: Track H (`H394`-`H396`)
- **Batch / Seat**: `21513-b299` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [PostgreSQL Documentation: `pg_restore`](https://www.postgresql.org/docs/current/app-pgrestore.html)

## 1. Execution Modes and Archive Compatibility

`pg_restore` reconstructs a PostgreSQL database from non-plain-text archives produced by `pg_dump` (custom `-Fc`, directory `-Fd`, or tar `-Ft`). It operates in two distinct modes:

- **Direct Database Restore (`-d dbname`)**: Connects to the target database and executes restoration commands directly (required for parallel `-j` execution).
- **SQL Script Generation (no `-d`)**: Emits plain-text SQL to stdout or `-f file`, matching `pg_dump` plain output; cannot parallelize execution itself.

`pg_restore` cannot synthesize formats absent from the archive (for example, an archive dumped with `--inserts` cannot be loaded via `COPY`).

## 2. Parallel Restore (`-j` / `--jobs`) and Atomicity Trade-Offs

| Option                                | Behavior                                                                                                                          | Hard Compatibility Constraints                                                                                                                        |
| ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `-j njobs` / `--jobs=njobs`           | Runs data loading, index builds, and constraint creation concurrently across up to `njobs` sessions.                              | Requires custom (`-Fc`) or directory (`-Fd`) format from a regular file/directory (never stdin/pipe). Mutually exclusive with `--single-transaction`. |
| `-1` / `--single-transaction`         | Wraps the entire restore in `BEGIN` / `COMMIT` for all-or-nothing atomicity.                                                      | Implies `--exit-on-error`. Cannot be combined with `--jobs` (`-j`) or `--create` (`-C`).                                                              |
| `-e` / `--exit-on-error`              | Halts immediately on the first SQL error instead of continuing and leaving a partially restored schema.                           | Default `pg_restore` behavior continues past errors unless `-e` or `-1` is explicitly passed.                                                         |
| `--section=pre-data\|data\|post-data` | Restores one phase at a time (`pre-data` DDL, `data` table rows + large objects, `post-data` indexes/triggers/rules/constraints). | Enables custom actions or differing `-j` concurrency between bulk data load and index builds.                                                         |

## 3. Selective and Reordered Restores via TOC Lists (`-l` / `-L`)

Non-plain-text archives carry a Table of Contents (TOC) that lets operators inspect, filter, or reorder objects before execution:

1. Extract the TOC: `pg_restore -l archive_dir > toc.list`.
2. Comment out (`;`) or filter unwanted entries (such as specific policies, subscriptions, or secondary indexes) and reorder independent items.
3. Replay selectively: `pg_restore -j 8 -L toc.list -d target_db --exit-on-error archive_dir`.

### Large Objects, Row Security, and Optimizer Statistics

- **Large Objects**: `pg_restore` cannot selectively restore large objects for a single table; an archive restores either all large objects or none (when excluded via `-L` or `-t`).
- **Row-Level Security (`--enable-row-security`)**: By default `pg_restore` sets `row_security = off` so all rows load cleanly (failing if the restoring role lacks bypass privileges). Pass `--enable-row-security` only when restoring as a non-bypass role into RLS-protected tables.
- **Optimizer Statistics**: Modern PostgreSQL `pg_restore` restores optimizer statistics if present in the dump; otherwise run `ANALYZE` across restored tables before serving production traffic.
- **`--disable-triggers`**: Applies only to data-only restores (`--data-only`) to bypass trigger firing during bulk load.
  | Option | Behavior | Hard Compatibility Constraints |
  | --- | --- | --- |
  | `-j njobs` / `--jobs=njobs` | Runs data loading, index builds, and constraint creation concurrently across up to `njobs` sessions. | Requires custom (`-Fc`) or directory (`-Fd`) format from a regular file/directory (never stdin/pipe). Mutually exclusive with `--single-transaction`. |
  | `-1` / `--single-transaction` | Wraps the entire restore in `BEGIN` / `COMMIT` for all-or-nothing atomicity. | Implies `--exit-on-error`. Cannot be combined with `--jobs` (`-j`) or `--create` (`-C`). |
  | `-e` / `--exit-on-error` | Halts immediately on the first SQL error instead of continuing and leaving a partially restored schema. | Default `pg_restore` behavior continues past errors unless `-e` or `-1` is explicitly passed. |
  | `--section=pre-data\|data\|post-data` | Restores one phase at a time (`pre-data` DDL, `data` table rows + large objects, `post-data` indexes/triggers/rules/constraints). | Enables custom actions or differing `-j` concurrency between bulk data load and index builds. |
