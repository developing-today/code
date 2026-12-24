# Research Supplement: PostgreSQL Progress Reporting (`pg_stat_progress_*`)

- **Batch**: `21513-b153` (`code-producer-seat`)
- **Track / Cells**: Track H (`H199`-`H201`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL's [Section 27.4: Progress Reporting](https://www.postgresql.org/docs/current/progress-reporting.html) and [Section 27.2: The Cumulative Statistics System](https://www.postgresql.org/docs/current/monitoring-stats.html), covering live backend progress views for `VACUUM`, `CREATE INDEX`/`REINDEX`, `ANALYZE`, `COPY`, `REPACK`/`CLUSTER`, and `BASE_BACKUP`.

## 2. Dynamic Progress Views vs Cumulative Statistics (`H199`)

PostgreSQL's progress reporting facility exposes live per-backend execution state independently of the cumulative statistics collector:

- **`pg_stat_progress_vacuum`**: One row per backend (including autovacuum workers) currently running `VACUUM`.
- **`pg_stat_progress_create_index`**: One row per backend running `CREATE INDEX` or `REINDEX`.
- **`pg_stat_progress_analyze`**: One row per backend (including autovacuum workers) running `ANALYZE`.
- **`pg_stat_progress_copy`**: One row per backend running `COPY FROM` or `COPY TO`.
- **Additional commands**: `REPACK` (and obsolete `CLUSTER`) and `BASE_BACKUP` (issued by `pg_basebackup`) also expose dedicated progress views.

## 3. `VACUUM` Phases and `maintenance_work_mem` Dead-Tuple Cycles (`H200`)

`pg_stat_progress_vacuum` surfaces key operational signals for long-running maintenance:

- **Block counters**: `heap_blks_total` is fixed at the start of the scan (blocks appended later are not visited by that `VACUUM`); `heap_blks_scanned` advances during `scanning heap`; `heap_blks_vacuumed` advances during `vacuuming heap` (unless the table has no indexes) and may jump forward when pages contain no dead tuples.
- **Memory-bounded index cycles**: `max_dead_tuple_bytes` (derived from `maintenance_work_mem`) and `dead_tuple_bytes` show how close `VACUUM` is to filling its dead-tuple buffer and triggering another `vacuuming indexes` pass (`index_vacuum_count`).
- **Tail phases**: After all heap and index vacuuming completes, `VACUUM` runs `cleaning up indexes` and then `truncating heap` to return empty trailing pages to the OS (which acquires an `ACCESS EXCLUSIVE` lock briefly and can block or be skipped under contention).

## 4. `ANALYZE` Phases and Partitioned Table Semantics (`H201`)

`pg_stat_progress_analyze` tracks `initializing`, `acquiring sample rows`, `acquiring inherited sample rows` (`child_tables_total`, `child_tables_done`, `current_child_table_relid`), `computing statistics`, `computing extended statistics`, and `finalizing analyze`.

- When `ANALYZE` runs on a partitioned table without `ONLY`, PostgreSQL reports progress first for the parent table (collecting inheritance statistics) and then recursively for each partition in sequence.

## 5. Actionable Engineering & Lint Takeaways

1. **Track `index_vacuum_count` and `dead_tuple_bytes / max_dead_tuple_bytes` during large vacuums**: Repeated index vacuum cycles indicate `maintenance_work_mem` (or `autovacuum_work_mem`) is undersized for table churn.
2. **Join `pg_stat_progress_*` with `pg_stat_activity` on `pid`**: Correlate `phase` stalls (such as `truncating heap` or concurrent index wait phases) with `wait_event_type` and blocking sessions.
3. **Never infer remaining `VACUUM` time linearly from `heap_blks_vacuumed`**: Skipped clean pages cause step jumps, and index passes add non-linear time outside the heap scan.

## 6. References

- [PostgreSQL Documentation: 27.4. Progress Reporting](https://www.postgresql.org/docs/current/progress-reporting.html)
- [PostgreSQL Documentation: 27.2. The Cumulative Statistics System](https://www.postgresql.org/docs/current/monitoring-stats.html)
