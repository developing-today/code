# Research Supplement: PostgreSQL `pg_statio_user_indexes` View

- **Batch / Cell**: `21513-b508` / Track H (`H673-H675`)
- **Primary Reference**: PostgreSQL Documentation -- The Cumulative Statistics System (`https://www.postgresql.org/docs/current/monitoring-stats.html#MONITORING-PG-STATIO-ALL-INDEXES-VIEW`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Schema

`pg_statio_user_indexes` reports cumulative block-level I/O statistics for every index on user tables in the current database (excluding `pg_catalog`, `information_schema`, and `pg_toast` indexes). Unlike `pg_statio_user_tables` (which aggregates index I/O across all indexes on a table), `pg_statio_user_indexes` breaks I/O down **per individual index**:

- Identifiers: `relid` (table OID), `indexrelid` (index OID), `schemaname`, `relname` (table name), `indexrelname` (index name).
- **`idx_blks_read`** (`bigint`): Number of disk/OS block reads (`BLCKSZ`, typically 8 KiB) issued for this index after missing PostgreSQL `shared_buffers`.
- **`idx_blks_hit`** (`bigint`): Number of buffer hits satisfied directly from PostgreSQL `shared_buffers` for this index.

## 2. Per-Index Buffer Hit Ratio Diagnostics

Joining `pg_statio_user_indexes` with `pg_stat_user_indexes` and `pg_relation_size(indexrelid)` pinpoints hot indexes that fail to stay resident in `shared_buffers`:

```sql
SELECT io.schemaname,
       io.relname,
       io.indexrelname,
       s.idx_scan,
       io.idx_blks_read,
       io.idx_blks_hit,
       round(100.0 * io.idx_blks_hit / NULLIF(io.idx_blks_hit + io.idx_blks_read, 0), 2) AS idx_hit_pct,
       pg_size_pretty(pg_relation_size(io.indexrelid)) AS idx_size
FROM pg_statio_user_indexes io
JOIN pg_stat_user_indexes s ON s.indexrelid = io.indexrelid
ORDER BY io.idx_blks_read DESC
LIMIT 20;
```

## 3. Common Root Causes of High `idx_blks_read`

- **Index bloat**: Heavy `UPDATE`/`DELETE` churn leaves sparse B-tree leaf pages; `REINDEX INDEX CONCURRENTLY` compacts the index so its working set fits back into `shared_buffers`.
- **Random-key indexes (UUIDv4)**: Random primary/secondary keys scatter inserts and lookups across the entire leaf layer, producing far worse buffer locality than monotonic keys (UUIDv7, `bigint` identity).
- **Undersized `shared_buffers` or unselective GIN/GiST scans**: Large inverted or spatial index scans can evict hot B-tree upper levels.

## 4. Caveats and Reset Semantics

- `idx_blks_read` includes reads served from the OS page cache, not exclusively physical disk I/O; pair with `track_io_timing = on` and `pg_stat_io` (PostgreSQL 16+) for physical latency attribution.
- Counters are cumulative since the last `pg_stat_reset()` or `pg_stat_reset_single_table_counters(indexrelid)`; scrape periodic deltas for alerting.
