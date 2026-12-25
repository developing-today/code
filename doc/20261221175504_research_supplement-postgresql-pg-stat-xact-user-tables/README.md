# Research Supplement: PostgreSQL -- `pg_stat_xact_user_tables`

- **Batch**: `21513-b501` (`offset-producer-seat`, Track H `H664-H666`)
- **Primary Sources**:
  - PostgreSQL Documentation, _Section 27.2: The Cumulative Statistics System (`pg_stat_xact_user_tables` / `pg_stat_xact_all_tables`)_ ([postgresql.org](https://www.postgresql.org/docs/current/monitoring-stats.html)).
  - Community operational discussion on transaction-scoped counter visibility ([DBA Stack Exchange #350005](https://dba.stackexchange.com/questions/350005/postgres-pg-stat-xact-user-tables-are-values-exact-during-the-transaction)).

## 1. View Scope and Relationship to `pg_stat_user_tables`

`pg_stat_xact_user_tables` reports table-access and tuple-mutation statistics accumulated **within the current transaction** for user tables (filtering `pg_stat_xact_all_tables` to exclude system catalog tables, just as `pg_stat_xact_sys_tables` shows only system tables).

PostgreSQL's cumulative statistics system buffers per-backend table counters locally during a transaction and flushes them into shared cumulative statistics only at transaction completion (or on explicit flush). Consequently:

- **`pg_stat_user_tables`** does NOT reflect scans, inserts, updates, or deletes performed inside an still-open transaction until that transaction ends.
- **`pg_stat_xact_user_tables`** exposes those in-flight, current-transaction counts immediately to the same session while the transaction is still active.

## 2. Included vs. Omitted Columns

`pg_stat_xact_user_tables` includes per-table identity (`relid`, `schemaname`, `relname`) and transaction-local activity counters (`seq_scan`, `seq_tup_read`, `idx_scan`, `idx_tup_fetch`, `n_tup_ins`, `n_tup_upd`, `n_tup_del`, `n_tup_hot_upd`, `n_tup_newpage_upd`).

As explicitly documented in PostgreSQL Section 27.2, **columns for live/dead tuple estimates and vacuum/analyze actions are NOT present** in `pg_stat_xact_*_tables` (`n_live_tup`, `n_dead_tup`, `last_vacuum`, `last_autovacuum`, `last_analyze`, `last_autoanalyze`, `vacuum_count`, `analyze_count`), because those are database-wide maintenance metrics rather than single-transaction deltas.

## 3. Operational Semantics and Caveats

- **Session-local visibility**: A monitoring agent connecting on a separate session cannot use `pg_stat_xact_user_tables` to inspect another backend's open transaction -- it only sees the querying session's own current transaction.
- **Debugging long batch transactions**: Inside a long-running migration or ETL transaction, querying `pg_stat_xact_user_tables` lets the session verify progress (`n_tup_ins`, `n_tup_upd`, `n_tup_del`, `n_tup_hot_upd`) before `COMMIT`.
- **Autocommit and single-statement transactions**: Outside an explicit `BEGIN ... COMMIT` block, each statement runs in its own transaction, so querying `pg_stat_xact_user_tables` in autocommit mode only observes the `SELECT` itself (returning zeros for prior committed DML).
- **Subtransactions and rollbacks**: Counters reflect operations performed during the transaction; rolled-back subtransactions or aborted transactions do not promote live tuple counts to `pg_stat_user_tables` upon rollback, though in-transaction counters track attempted DML work.

## 4. References

1. _PostgreSQL Documentation -- Section 27.2: The Cumulative Statistics System_: https://www.postgresql.org/docs/current/monitoring-stats.html
2. _DBA Stack Exchange -- `pg_stat_xact_user_tables` transaction-scoped behavior_: https://dba.stackexchange.com/questions/350005/postgres-pg-stat-xact-user-tables-are-values-exact-during-the-transaction
