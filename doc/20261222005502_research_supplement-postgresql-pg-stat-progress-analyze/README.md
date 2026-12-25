# Research Supplement: PostgreSQL `pg_stat_progress_analyze`

- **Batch / Track**: `21513-b515` / Track H (`H682-H684`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: https://www.postgresql.org/docs/current/progress-reporting.html#ANALYZE-PROGRESS-REPORTING

## 1. Purpose

Introduced in PostgreSQL 13, `pg_stat_progress_analyze` exposes real-time progress for every backend currently executing an `ANALYZE` command, whether invoked manually or triggered by autovacuum. Each active analyze session appears as one row until the command completes.

## 2. View Columns

| Column                      | Type               | Meaning                                                                                 |
| --------------------------- | ------------------ | --------------------------------------------------------------------------------------- |
| `pid`                       | `integer`          | Process ID of the backend running `ANALYZE`.                                            |
| `datid`                     | `oid`              | OID of the database to which the backend is connected.                                  |
| `datname`                   | `name`             | Name of the database.                                                                   |
| `relid`                     | `oid`              | OID of the table being analyzed.                                                        |
| `phase`                     | `text`             | Current processing phase of the analyze operation.                                      |
| `sample_blks_total`         | `bigint`           | Total number of blocks to sample in the target table.                                   |
| `sample_blks_scanned`       | `bigint`           | Number of blocks scanned so far during sampling.                                        |
| `ext_stats_total`           | `bigint`           | Total number of extended statistics objects (`CREATE STATISTICS`) to compute.           |
| `ext_stats_computed`        | `bigint`           | Number of extended statistics objects computed so far.                                  |
| `child_tables_total`        | `bigint`           | Total number of child tables to scan for inherited/partitioned statistics.              |
| `child_tables_done`         | `bigint`           | Number of child tables completed so far.                                                |
| `current_child_table_relid` | `oid`              | OID of the child table currently being scanned (when applicable).                       |
| `delay_time`                | `double precision` | Cumulative milliseconds spent sleeping due to cost-based vacuum delay (PostgreSQL 18+). |

## 3. Lifecycle Phases

An `ANALYZE` execution transitions through the following `phase` values:

1. `initializing`: Preparing to analyze the target relation.
2. `acquiring sample rows`: Scanning blocks of the target table to collect a random sample of rows (updating `sample_blks_scanned` against `sample_blks_total`).
3. `acquiring inherited sample rows`: Collecting samples across child partitions or inherited tables (updating `child_tables_done` and `current_child_table_relid`).
4. `computing statistics`: Calculating per-column statistics (MCVs, histograms, `n_distinct`, correlation) from the sampled rows.
5. `computing extended statistics`: Building multivariate statistics defined via `CREATE STATISTICS` (`ext_stats_computed` / `ext_stats_total`).
6. `finalizing analyze`: Updating `pg_statistic`, `pg_statistic_ext_data`, and `pg_class` metadata.

## 4. Operational Diagnostics

- **Stalled or Slow Analyze**: Joining `pg_stat_progress_analyze` with `pg_stat_activity` on `pid` distinguishes I/O-bound block sampling (`acquiring sample rows`), CPU-bound statistics computation (`computing statistics`), and lock waits (`wait_event_type = 'Lock'`).
- **Partitioned Tables**: High `child_tables_total` values explain why parent-table `ANALYZE` runs significantly longer than individual partition analyzes; monitoring `child_tables_done` and `current_child_table_relid` identifies slow partitions.
