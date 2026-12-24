# Research Supplement: PostgreSQL `pg_stat_xact_all_tables` (In-Transaction Table Statistics)

- **Track / Slice**: Track H (H643-H645)
- **Batch**: `21513-b486` (`code-producer-seat`)
- **Base Commit**: `f1977ef7309efbfa260c06e9e9e374df3dbc81aa`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _Chapter 27.2: The Cumulative Statistics System (`pg_stat_xact_all_tables`, `pg_stat_xact_sys_tables`, `pg_stat_xact_user_tables`)_ ([postgresql.org/docs/current/monitoring-stats.html](https://www.postgresql.org/docs/current/monitoring-stats.html))

## 1. Purpose and Visibility Semantics

In PostgreSQL's cumulative statistics system, counters in `pg_stat_all_tables` (and its filtered siblings `pg_stat_sys_tables` / `pg_stat_user_tables`) are updated when transactions complete and report their accumulated deltas. During a long-running or multi-statement transaction, actions performed so far within the **current transaction** are not yet folded into `pg_stat_all_tables`.

**`pg_stat_xact_all_tables`** exposes those uncommitted, per-backend in-transaction counters directly:

- **`pg_stat_xact_all_tables`**: one row per table in the current database, showing scan and tuple-modification counts (`n_tup_ins`, `n_tup_upd`, `n_tup_del`, `n_tup_hot_upd`, `n_tup_newpage_upd`, `seq_scan`, `idx_scan`, etc.) performed so far within the **current transaction**.
- **`pg_stat_xact_sys_tables`**: same as `pg_stat_xact_all_tables`, filtered to system catalog tables only.
- **`pg_stat_xact_user_tables`**: same as `pg_stat_xact_all_tables`, filtered to user tables only.

## 2. Structural Differences from `pg_stat_all_tables`

| Aspect                        | `pg_stat_all_tables`                                                                         | `pg_stat_xact_all_tables`                                                             |
| ----------------------------- | -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| **Scope**                     | Database-wide cumulative counters across committed/reported transactions.                    | Current backend's active transaction only (not yet merged into `pg_stat_all_tables`). |
| **Live / dead row estimates** | Included (`n_live_tup`, `n_dead_tup`, `n_mod_since_analyze`, `n_ins_since_vacuum`).          | **Omitted** -- not meaningful for uncommitted local deltas.                           |
| **Vacuum / analyze columns**  | Included (`last_vacuum`, `last_autovacuum`, `last_analyze`, `last_autoanalyze`, and counts). | **Omitted** -- vacuum and analyze actions are not tracked per-transaction here.       |
| **Companion function view**   | `pg_stat_user_functions`                                                                     | `pg_stat_xact_user_functions` (counts only calls during the current transaction).     |

## 3. Diagnostic and Testing Patterns

1. **Verifying batch/migration behavior before `COMMIT`**: Inside an explicit `BEGIN ... ROLLBACK` test transaction, querying `pg_stat_xact_user_tables` lets engineers verify sequential vs. index scan counts and `n_tup_hot_upd` ratios without committing test writes or waiting for stats-collector flush intervals.
2. **Separating uncommitted write amplification**: When debugging a multi-step transaction or stored procedure that unexpectedly bloats a table, sampling `pg_stat_xact_user_tables` between statements pinpoints which exact step triggered large `n_tup_ins`/`n_tup_upd`/`n_tup_del` surges.
3. **Avoid cross-session expectations**: Because `pg_stat_xact_*` reflects only the calling session's current transaction, external monitoring scrapers cannot observe another backend's uncommitted `pg_stat_xact_all_tables` counters.
