# Research Supplement: PostgreSQL `pg_stat_sys_tables`

- **Batch / Track**: `21513-b519` / Track H (`H688-H690`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: https://www.postgresql.org/docs/current/monitoring-stats.html#MONITORING-PG-STAT-ALL-TABLES-VIEW

## 1. Purpose

`pg_stat_sys_tables` is a PostgreSQL cumulative statistics view with the exact same columns as `pg_stat_all_tables`, filtered exclusively to system catalog relations (`pg_catalog`, `information_schema`, and `pg_toast` schemas). It provides direct visibility into scan patterns, tuple churn, dead-tuple accumulation, and vacuum/analyze activity on PostgreSQL's internal metadata tables.

## 2. Key Columns

| Column                                                                   | Purpose                                                                        |
| ------------------------------------------------------------------------ | ------------------------------------------------------------------------------ |
| `relid`, `schemaname`, `relname`                                         | OID, schema name, and relation name of the system catalog table.               |
| `seq_scan`, `seq_tup_read`                                               | Count of sequential scans initiated and live rows fetched by sequential scans. |
| `idx_scan`, `idx_tup_fetch`                                              | Count of index scans initiated and live rows fetched by index scans.           |
| `n_tup_ins`, `n_tup_upd`, `n_tup_del`, `n_tup_hot_upd`                   | Cumulative inserts, updates, deletes, and HOT updates on the catalog table.    |
| `n_live_tup`, `n_dead_tup`                                               | Estimated live and dead tuple counts (key indicators of catalog bloat).        |
| `n_mod_since_analyze`                                                    | Estimated rows modified since the table was last analyzed.                     |
| `last_vacuum`, `last_autovacuum`, `vacuum_count`, `autovacuum_count`     | Timestamps and counts of manual and autovacuum runs.                           |
| `last_analyze`, `last_autoanalyze`, `analyze_count`, `autoanalyze_count` | Timestamps and counts of manual and autoanalyze runs.                          |

## 3. Operational Diagnostics: Detecting System Catalog Bloat

- **Temporary Table Churn**: Workloads that repeatedly create and drop temporary tables generate heavy insert/delete churn on `pg_attribute`, `pg_class`, `pg_type`, and `pg_depend`. Elevated `n_dead_tup` or rising `n_tup_del` on these relations in `pg_stat_sys_tables` warns of impending catalog bloat.
- **Planner Latency Degradation**: Severe bloat in `pg_attribute` or `pg_statistic` slows down query planning across all sessions. Checking `last_autovacuum` and `n_dead_tup` in `pg_stat_sys_tables` identifies whether autovacuum is keeping up with catalog churn or needs lower scale-factor thresholds.
