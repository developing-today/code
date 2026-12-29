# Research Supplement: PostgreSQL System View -- `pg_statio_sys_tables`

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track H (`H700-H702`)
- **Primary Standard**: PostgreSQL Documentation -- _The Cumulative Statistics System_ (`pg_statio_sys_tables`)
- **Related Views**: `pg_statio_all_tables`, `pg_statio_user_tables`, `pg_statio_sys_indexes`, `pg_stat_sys_tables`, `pg_stat_io`
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and View Definition

`pg_statio_sys_tables` exposes cumulative **block-level I/O statistics** (shared buffer hits vs. storage/OS reads) for every **system catalog table** in the current database. It is a filtered projection of `pg_statio_all_tables` restricted to relations whose schema is `pg_catalog`, `information_schema`, or matches `^pg_toast` (`n.nspname IN ('pg_catalog', 'information_schema') OR n.nspname ~ '^pg_toast'`).

## 2. Column Reference

| Column            | Type     | Meaning                                                                                |
| :---------------- | :------- | :------------------------------------------------------------------------------------- |
| `relid`           | `oid`    | OID of the system table (`pg_class.oid`).                                              |
| `schemaname`      | `name`   | Schema name (`pg_catalog`, `information_schema`, or `pg_toast*`).                      |
| `relname`         | `name`   | Table name (e.g., `pg_attribute`, `pg_class`, `pg_statistic`).                         |
| `heap_blks_read`  | `bigint` | Number of disk/OS blocks read from this table's main heap fork.                        |
| `heap_blks_hit`   | `bigint` | Number of shared buffer cache hits on this table's main heap fork.                     |
| `idx_blks_read`   | `bigint` | Total disk/OS blocks read across all indexes on this table.                            |
| `idx_blks_hit`    | `bigint` | Total shared buffer cache hits across all indexes on this table.                       |
| `toast_blks_read` | `bigint` | Disk/OS blocks read from this table's TOAST table (if any; `NULL` if no TOAST table).  |
| `toast_blks_hit`  | `bigint` | Shared buffer cache hits on this table's TOAST table (`NULL` if no TOAST table).       |
| `tidx_blks_read`  | `bigint` | Disk/OS blocks read from this table's TOAST table index (`NULL` if no TOAST table).    |
| `tidx_blks_hit`   | `bigint` | Shared buffer cache hits on this table's TOAST table index (`NULL` if no TOAST table). |

## 3. Diagnostic Semantics and Edge Cases

1. **Buffer Hit Ratio Interpretation**:
   - Catalog tables (`pg_attribute`, `pg_class`, `pg_index`, `pg_statistic`) are heavily cached in both PostgreSQL `shared_buffers` and per-backend `SysCache` / `RelCache`.
   - High `heap_blks_read` or `idx_blks_read` on `pg_attribute` or `pg_class` indicates either severe `shared_buffers` pressure, catalog bloat (e.g., from rapid temporary table create/drop cycles), or frequent new backend connections warming cold `RelCache` entries.
2. **OS Page Cache Caveat**: `*_blks_read` counts misses in PostgreSQL's **shared buffers** (requiring a `pread`/`read` syscall), NOT necessarily physical disk I/O -- the block may still be served from the Linux kernel page cache.
3. **TOAST Bloat on `pg_statistic` / `pg_rewrite`**: Large view definitions (`pg_rewrite`) or wide-column MCV/histogram arrays (`pg_statistic`) spill into system TOAST tables; elevated `toast_blks_read` on `pg_statistic` often correlates with high `default_statistics_target` and frequent `ANALYZE` runs.
4. **Resetting Counters**: Counters are cumulative per database and reset via `pg_stat_reset()` or `pg_stat_reset_single_table_counters(relid)`.

## 4. Implementation & Audit Checklist for Spec-Gen

- Guard against division-by-zero when computing hit ratios: `CASE WHEN (heap_blks_hit + heap_blks_read) = 0 THEN NULL ELSE heap_blks_hit::float / (heap_blks_hit + heap_blks_read) END`.
- Handle `NULL` values in `toast_blks_*` and `tidx_blks_*` via `COALESCE(..., 0)` when aggregating total table I/O across forks.
- Correlate `pg_statio_sys_tables` spikes with `pg_stat_sys_tables.n_dead_tup` to distinguish catalog bloat (temp-table churn) from undersized `shared_buffers`.
- Remember `pg_statio_sys_tables` is database-scoped; shared catalogs (`pg_database`, `pg_authid`) appear across databases with shared relation OIDs.
