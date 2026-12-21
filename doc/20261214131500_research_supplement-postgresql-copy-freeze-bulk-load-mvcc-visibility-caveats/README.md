# Research Supplement: PostgreSQL `COPY ... FREEZE` -- Pre-Frozen Bulk Loads & MVCC Visibility Caveats

- **Batch**: `21513-b159` (`code-producer-seat`)
- **Track / Cells**: Track H (`H208`-`H210`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL's documentation for [`COPY`](https://www.postgresql.org/docs/current/sql-copy.html) and [`VACUUM`](https://www.postgresql.org/docs/current/sql-vacuum.html), focusing on `COPY ... FREEZE` for initial bulk data loading, its MVCC snapshot-visibility exception, progress reporting via `pg_stat_progress_copy`, and operational limitations (`ON_ERROR`, row-level security, and partitioned tables).

## 2. Pre-Frozen Initial Bulk Loading (`H208`)

- **Avoids double-writing pages via post-load `VACUUM FREEZE`**: `COPY table FROM ... (FREEZE)` writes newly loaded heap tuples already frozen -- equivalent to running `VACUUM FREEZE` (`vacuum_freeze_min_age = 0`, `vacuum_freeze_table_age = 0`) afterward -- saving significant I/O and WAL overhead on initial table population (used by `pgbench` for ordinary non-partitioned table initialization).
- **`COPY FROM` only**: The `FREEZE` option is valid exclusively with `COPY FROM` (never `COPY TO`).

## 3. MVCC Snapshot Visibility Violation (`H209`)

- **Immediate visibility across all sessions**: PostgreSQL's `COPY` reference explicitly warns that once `COPY ... FREEZE` commits, **all** other sessions -- including already-open `REPEATABLE READ` / `SERIALIZABLE` transactions holding earlier snapshots -- immediately see the newly loaded frozen rows.
- **When it is safe**: Restrict `COPY ... FREEZE` to initial ETL loads, freshly created or truncated staging tables, or maintenance windows where no concurrent analytical or serializable transactions expect snapshot isolation against the target table.

## 4. Progress Reporting, `ON_ERROR` & Operational Limits (`H210`)

- **Live progress**: Every backend executing `COPY` reports live counters in `pg_stat_progress_copy`.
- **Error handling (`ON_ERROR`)**: By default, `COPY FROM` aborts on the first malformed input row; `ON_ERROR` (`ignore` / `set_null`) paired with `LOG_VERBOSITY` (`default`, `verbose`, `silent`) enables best-effort ingestion.
- **Unsupported targets**: `COPY FROM` is not supported on tables with Row-Level Security (RLS) enabled (use `INSERT` instead), and `WHERE` predicates in `COPY FROM` cannot reference subqueries, system columns, or generated columns.

## 5. Actionable Engineering & Lint Takeaways

1. **Use `COPY ... FREEZE` only on freshly created or truncated tables isolated from concurrent MVCC readers**: Never run `COPY ... FREEZE` against live tables read by `REPEATABLE READ` / `SERIALIZABLE` snapshots.
2. **Monitor large bulk loads via `pg_stat_progress_copy` and run `ANALYZE` afterward**: Freezing tuples does not populate planner statistics automatically.
3. **Verify RLS is disabled (or use `INSERT`) on target tables before automating `COPY FROM` pipelines**: `COPY FROM` fails on RLS-enabled tables.

## 6. References

- [PostgreSQL Documentation: `COPY` (`FREEZE`, `ON_ERROR`, `WHERE`)](https://www.postgresql.org/docs/current/sql-copy.html)
- [PostgreSQL Documentation: `VACUUM` (`FREEZE`)](https://www.postgresql.org/docs/current/sql-vacuum.html)
