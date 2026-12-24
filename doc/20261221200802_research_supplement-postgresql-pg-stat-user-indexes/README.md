# Research Supplement: PostgreSQL `pg_stat_user_indexes` View

- **Batch / Cell**: `21513-b506` / Track H (`H670-H672`)
- **Primary Reference**: PostgreSQL Documentation -- The Cumulative Statistics System (`https://www.postgresql.org/docs/current/monitoring-stats.html#MONITORING-PG-STAT-ALL-INDEXES-VIEW`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Schema

`pg_stat_user_indexes` reports cumulative scan and tuple statistics for every index on user tables in the current database (excluding `pg_catalog`, `information_schema`, and `pg_toast` indexes). Key columns include:

- Identifiers: `relid` (table OID), `indexrelid` (index OID), `schemaname`, `relname` (table name), `indexrelname` (index name).
- **`idx_scan`** (`bigint`): Number of index scans initiated on this index.
- **`last_idx_scan`** (`timestamp with time zone`, PostgreSQL 16+): Timestamp of the most recent scan on this index.
- **`idx_tup_read`** (`bigint`): Number of index entries returned by scans on this index.
- **`idx_tup_fetch`** (`bigint`): Number of live table rows fetched by simple index scans using this index.

## 2. Interpreting `idx_tup_read` vs `idx_tup_fetch`

- **Simple Index Scan**: Increments both `idx_tup_read` and `idx_tup_fetch` (roughly proportional, except for dead tuples filtered out during heap visits).
- **Index-Only Scan**: Increments `idx_tup_read` when visibility-map pages are all-visible, while `idx_tup_fetch` stays 0 (no heap fetch needed).
- **Bitmap Index Scan + Bitmap Heap Scan**: Increments `idx_scan` and `idx_tup_read` on the index, but **does not** increment `idx_tup_fetch` (heap fetches are attributed to the table rather than a single index because multiple bitmaps may be AND/OR-combined).

## 3. Safe Unused-Index Auditing

Finding candidate unused indexes typically joins `pg_stat_user_indexes` with `pg_index` and `pg_relation_size(indexrelid)`:

```sql
SELECT s.schemaname,
       s.relname,
       s.indexrelname,
       s.idx_scan,
       pg_size_pretty(pg_relation_size(s.indexrelid)) AS index_size
FROM pg_stat_user_indexes s
JOIN pg_index i ON i.indexrelid = s.indexrelid
WHERE s.idx_scan = 0
  AND NOT i.indisunique
  AND NOT i.indisprimary
ORDER BY pg_relation_size(s.indexrelid) DESC;
```

**Critical caveats before dropping any index**:

- **Unique / exclusion constraints**: An index with `idx_scan = 0` may still be enforcing `UNIQUE` or `PRIMARY KEY` integrity on writes.
- **Read replicas**: `pg_stat_user_indexes` is local to each PostgreSQL instance; an index unused on the primary may be essential for reporting queries on a streaming standby.
- **Statistics reset window**: Check `pg_stat_database.stats_reset` to ensure counters span a full business cycle (e.g., month-end jobs) before concluding an index is unused.
