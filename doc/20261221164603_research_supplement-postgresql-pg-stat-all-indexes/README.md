# Research Supplement: PostgreSQL -- `pg_stat_all_indexes`

- **Batch**: `21513-b499` (`offset-producer-seat`, Track H `H661-H663`)
- **Primary Sources**:
  - PostgreSQL Documentation, _Section 27.2: The Cumulative Statistics System -- Collected Statistics Views (`pg_stat_all_indexes`)_ ([postgresql.org](https://www.postgresql.org/docs/current/monitoring-stats.html)).
  - EDB, _Effective PostgreSQL Monitoring: Utilizing `pg_stat_all_tables` and `pg_stat_all_indexes`_ ([enterprisedb.com](https://www.enterprisedb.com/blog/effective-postgresql-monitoring-utilizing-pg-stat-all-tables-and-indexes-postgresql-16)).

## 1. View Scope and Companion Views

`pg_stat_all_indexes` is a cumulative statistics view containing one row for every index in the current database, reporting index-access activity collected by PostgreSQL's cumulative statistics system.

Two filtered companion views expose the exact same columns:

- `pg_stat_sys_indexes`: Restricts output to indexes on system catalog tables (`pg_catalog`, `information_schema`, TOAST tables).
- `pg_stat_user_indexes`: Restricts output to indexes on user tables, which is the standard starting point for application index audits.

For block-level I/O hit/read counters on indexes rather than logical scan/tuple counts, pair this view with `pg_statio_all_indexes` (and `pg_statio_user_indexes`).

## 2. Key Columns and Semantics

| Column          | Type          | Meaning                                                                                                                             |
| --------------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `relid`         | `oid`         | OID of the table for this index                                                                                                     |
| `indexrelid`    | `oid`         | OID of the index                                                                                                                    |
| `schemaname`    | `name`        | Schema name containing the index                                                                                                    |
| `relname`       | `name`        | Table name                                                                                                                          |
| `indexrelname`  | `name`        | Index name                                                                                                                          |
| `idx_scan`      | `bigint`      | Number of index scans initiated on this index                                                                                       |
| `last_idx_scan` | `timestamptz` | Timestamp of the last scan on this index (added in PostgreSQL 16; reflects the end time of the transaction that performed the scan) |
| `idx_tup_read`  | `bigint`      | Number of index entries returned by scans on this index                                                                             |
| `idx_tup_fetch` | `bigint`      | Number of live table/heap rows fetched by simple index scans using this index                                                       |

### Interpreting `idx_tup_read` vs. `idx_tup_fetch`

- **`idx_tup_read`** counts index entries returned from the index itself (including entries later discarded by heap visibility checks, and entries read during index-only scans or bitmap index scans).
- **`idx_tup_fetch`** counts live heap rows fetched by **simple** index scans. Bitmap index scans increment `idx_tup_read` on the index, while the subsequent bitmap heap scan does not increment `idx_tup_fetch`. Index-only scans that resolve purely from the visibility map also increment `idx_tup_read` without incrementing `idx_tup_fetch`.

## 3. Operational Patterns and Caveats

- **Detecting unused indexes**: Filter `pg_stat_user_indexes` for `idx_scan = 0` (or stale `last_idx_scan`) joined with `pg_index` (`NOT indisunique AND NOT indisprimary`) and `pg_relation_size(indexrelid)` to identify write-amplifying indexes safe to drop.
- **Unique constraint caveat**: Unique indexes enforced solely for uniqueness checks during `INSERT`/`UPDATE` may show `idx_scan = 0` even though they are critical for data integrity. Never drop a unique or primary-key index based solely on `idx_scan`.
- **Read replicas**: Statistics are tracked per server instance. An index unused on the primary (`idx_scan = 0`) may be heavily queried on streaming read replicas; always aggregate `pg_stat_user_indexes` across primary and all standbys before dropping an index.
- **Statistics resets and `last_idx_scan` precision**: Check `stats_reset` in `pg_stat_database` to confirm the observation window is long enough (e.g., covering monthly/quarterly batch jobs). Remember `last_idx_scan` records transaction completion time rather than statement execution time.

## 4. References

1. _PostgreSQL Documentation -- Section 27.2: The Cumulative Statistics System_: https://www.postgresql.org/docs/current/monitoring-stats.html
2. _EDB -- Effective PostgreSQL Monitoring (`pg_stat_all_tables` and `pg_stat_all_indexes`)_: https://www.enterprisedb.com/blog/effective-postgresql-monitoring-utilizing-pg-stat-all-tables-and-indexes-postgresql-16
