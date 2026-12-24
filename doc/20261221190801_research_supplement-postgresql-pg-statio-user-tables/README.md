# Research Supplement: PostgreSQL `pg_statio_user_tables` View

- **Batch / Cell**: `21513-b504` / Track H (`H667-H669`)
- **Primary Reference**: PostgreSQL Documentation -- The Cumulative Statistics System (`https://www.postgresql.org/docs/current/monitoring-stats.html#MONITORING-PG-STATIO-ALL-TABLES-VIEW`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Relation to Sibling Views

`pg_statio_user_tables` reports cumulative block-level I/O statistics for every user table in the current database. It has the exact same schema as `pg_statio_all_tables`, filtered to exclude system catalogs (`pg_catalog`, `information_schema`) and TOAST schemas (`pg_toast`):

- `pg_statio_all_tables`: All regular and partitioned-leaf tables (user + system).
- `pg_statio_sys_tables`: Only system tables (`pg_catalog`, `information_schema`, `pg_toast`).
- `pg_statio_user_tables`: Only user tables, making it the primary view for application-level buffer-cache diagnostics.

## 2. Column Semantics

Each row identifies a relation (`relid`, `schemaname`, `relname`) and eight `bigint` block counters (each block is `BLCKSZ`, typically 8 KiB):

- **Heap blocks**: `heap_blks_read` (disk/OS reads into PostgreSQL shared buffers) and `heap_blks_hit` (requests satisfied directly from PostgreSQL shared buffers).
- **Index blocks**: `idx_blks_read` and `idx_blks_hit` (summed across all indexes on the table).
- **TOAST table blocks**: `toast_blks_read` and `toast_blks_hit` (NULL if the table has no TOAST table).
- **TOAST index blocks**: `tidx_blks_read` and `tidx_blks_hit` (NULL if the table has no TOAST table).

## 3. Buffer Cache Hit Ratio and OS Page-Cache Caveat

The per-table heap shared-buffer hit ratio is commonly computed as:

```sql
SELECT schemaname,
       relname,
       heap_blks_read,
       heap_blks_hit,
       round(100.0 * heap_blks_hit / NULLIF(heap_blks_hit + heap_blks_read, 0), 2) AS heap_hit_pct
FROM pg_statio_user_tables
ORDER BY heap_blks_read DESC;
```

**Important caveat**: `*_blks_read` counts misses in PostgreSQL's `shared_buffers` that resulted in a `read()` / `pread()` call to the operating system. Many of those reads are satisfied from the Linux/OS page cache rather than physical storage I/O. For physical disk latency and read/write timing, combine `pg_statio_user_tables` with `track_io_timing = on` and `pg_stat_io` (PostgreSQL 16+).

## 4. Operational Notes and Reset Semantics

- Counters are cumulative since the last `pg_stat_reset()` (database-wide) or `pg_stat_reset_single_table_counters(relid)` (per-table), so production monitoring should scrape deltas over fixed intervals rather than relying on lifetime ratios.
- High `toast_blks_read` relative to `heap_blks_read` indicates wide columns (JSONB, `text`, `bytea`) are being detoasted frequently during scans; projecting only needed columns or indexing extracted fields reduces TOAST I/O.
