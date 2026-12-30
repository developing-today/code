# Research Supplement: PostgreSQL `pg_stat_progress_cluster`

- **Batch / Track**: `21513-b517` / Track H (`H685-H687`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: https://www.postgresql.org/docs/current/progress-reporting.html#CLUSTER-PROGRESS-REPORTING

## 1. Purpose

Introduced in PostgreSQL 12, `pg_stat_progress_cluster` reports live execution progress for every backend currently running either `CLUSTER` or `VACUUM FULL`. Each active operation appears as a single row until completion.

## 2. View Columns

| Column                | Type      | Meaning                                                                        |
| --------------------- | --------- | ------------------------------------------------------------------------------ |
| `pid`                 | `integer` | Process ID of the backend running the command.                                 |
| `datid`               | `oid`     | OID of the database to which the backend is connected.                         |
| `datname`             | `name`    | Name of the database.                                                          |
| `relid`               | `oid`     | OID of the table being rewritten.                                              |
| `command`             | `text`    | Command being executed: `'CLUSTER'` or `'VACUUM FULL'`.                        |
| `phase`               | `text`    | Current processing phase of the rewrite.                                       |
| `cluster_index_relid` | `oid`     | OID of the index used to order tuples (`CLUSTER` only; `0` for `VACUUM FULL`). |
| `heap_tuples_scanned` | `bigint`  | Number of heap tuples scanned so far.                                          |
| `heap_tuples_written` | `bigint`  | Number of live heap tuples written into the new table file.                    |
| `heap_blks_total`     | `bigint`  | Total number of heap blocks in the original table (when sequential scanning).  |
| `heap_blks_scanned`   | `bigint`  | Number of heap blocks scanned so far (during `seq scanning heap`).             |
| `index_rebuild_count` | `bigint`  | Number of indexes rebuilt so far.                                              |

## 3. Lifecycle Phases

A `CLUSTER` or `VACUUM FULL` backend progresses through:

1. `initializing`: Preparing the rewrite operation.
2. `seq scanning heap`: Sequentially scanning the heap (used by `VACUUM FULL`, or `CLUSTER` when planner chooses sequential scan + sort).
3. `index scanning heap`: Scanning the heap via `cluster_index_relid` (`CLUSTER` only).
4. `sorting tuples`: Sorting scanned tuples into index order (`CLUSTER` with seq-scan + sort).
5. `writing new heap`: Writing sorted tuples into the newly allocated relation file.
6. `swapping relation files`: Atomically swapping the old and new relfilenodes in system catalogs.
7. `rebuilding index`: Rebuilding each secondary index on the table (`index_rebuild_count` increments per index).
8. `performing final cleanup`: Completing transaction and file cleanup.

## 4. Operational Diagnostics

- **Lock Impact**: Both `CLUSTER` and `VACUUM FULL` hold an `ACCESS EXCLUSIVE` lock on the target table for the entire duration, blocking all reads and writes, and require up to 2x free disk space while the new heap and indexes coexist with the old files.
- **Progress Estimation**: During `seq scanning heap`, `heap_blks_scanned / heap_blks_total` gives direct heap-scan completion; during `rebuilding index`, compare `index_rebuild_count` against the table's total index count in `pg_index`.
