# Research Supplement: PostgreSQL -- `pg_statio_all_indexes`

- **Track / Cells**: Track H (`H652-H654`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _PostgreSQL Documentation -- Section 27.2: The Cumulative Statistics System_, <https://www.postgresql.org/docs/current/monitoring-stats.html>

## 1. Purpose & Companion Views

`pg_statio_all_indexes` reports one row for every index in the current database, exposing block-level shared-buffer I/O statistics specific to that index. PostgreSQL provides two filtered companion views over the exact same schema:

- **`pg_statio_sys_indexes`**: Restricted to indexes on system catalog tables.
- **`pg_statio_user_indexes`**: Restricted to indexes on user tables (excluding system catalogs).

## 2. Columns & Interpretation

| Column          | Type     | Meaning                                                                                                      |
| --------------- | -------- | ------------------------------------------------------------------------------------------------------------ |
| `relid`         | `oid`    | OID of the parent table for this index                                                                       |
| `indexrelid`    | `oid`    | OID of the index                                                                                             |
| `schemaname`    | `name`   | Name of the schema containing the index                                                                      |
| `relname`       | `name`   | Name of the parent table                                                                                     |
| `indexrelname`  | `name`   | Name of the index                                                                                            |
| `idx_blks_read` | `bigint` | Number of disk blocks read from this index (missed PostgreSQL `shared_buffers`; may still hit OS page cache) |
| `idx_blks_hit`  | `bigint` | Number of buffer hits in PostgreSQL `shared_buffers` for this index                                          |

## 3. Diagnostic Patterns

- **Index Buffer Cache Hit Ratio**: Computing `idx_blks_hit::float / NULLIF(idx_blks_hit + idx_blks_read, 0)` per index in `pg_statio_user_indexes` surfaces indexes that are thrashing `shared_buffers` due to oversized working sets or B-tree bloat.
- **Cross-Joining with `pg_stat_user_indexes`**: Joining `pg_statio_user_indexes` with `pg_stat_user_indexes` (`idx_scan`, `idx_tup_read`, `idx_tup_fetch`) distinguishes high-I/O indexes caused by heavy query traffic from high-I/O indexes caused by write amplification on rarely scanned indexes (`idx_scan = 0` with non-zero `idx_blks_read` / `idx_blks_hit` from `INSERT`/`UPDATE` maintenance).
