# PostgreSQL `pg_statio_sys_indexes` System Catalog Index I/O Statistics View

- **Batch**: `21513-b531` (`offset-producer-seat`, Track H, cells `H703-H705`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation -- The Cumulative Statistics System (`pg_statio_sys_indexes`), `https://www.postgresql.org/docs/current/monitoring-stats.html`

## 1. Overview and Scope

`pg_statio_sys_indexes` is a built-in PostgreSQL cumulative statistics view that reports block-level I/O activity for indexes belonging to system catalog tables (those in `pg_catalog`, `information_schema`, and `pg_toast`). It is a filtered projection of `pg_statio_all_indexes` restricted to system schemas, complementing `pg_statio_user_indexes` (which covers non-system relations) and `pg_stat_sys_indexes` (which tracks logical scan/tuple counts rather than buffer-level block I/O).

Monitoring `pg_statio_sys_indexes` is critical in high-concurrency or multi-tenant PostgreSQL deployments where heavy DDL, prepared statement invalidation, connection churn, or large schema counts cause elevated pressure on system catalog indexes such as `pg_class_oid_index`, `pg_attribute_relid_attnum_index`, and `pg_statistic_relid_att_inh_index`.

## 2. View Schema and Column Semantics

Each row in `pg_statio_sys_indexes` corresponds to one index on a system catalog table in the current database:

| Column          | Type     | Semantics                                                                  |
| --------------- | -------- | -------------------------------------------------------------------------- |
| `relid`         | `oid`    | OID of the parent system catalog table (`pg_class.oid`).                   |
| `indexrelid`    | `oid`    | OID of the index relation itself (`pg_class.oid`).                         |
| `schemaname`    | `name`   | Schema name (`pg_catalog`, `pg_toast`, or `information_schema`).           |
| `relname`       | `name`   | Name of the parent system catalog table.                                   |
| `indexrelname`  | `name`   | Name of the system catalog index.                                          |
| `idx_blks_read` | `bigint` | Number of disk blocks read from storage (or OS page cache) for this index. |
| `idx_blks_hit`  | `bigint` | Number of buffer hits in PostgreSQL `shared_buffers` for this index.       |

### Key Accounting Rules

1. **Buffer Hit vs. OS Page Cache**: `idx_blks_read` increments whenever a requested 8 KiB index block is not found in PostgreSQL `shared_buffers`, even if the operating system fulfills the `read()` syscall from kernel page cache without physical disk I/O.
2. **Cumulative Per-Database Scope**: Counters accumulate from the last `pg_stat_reset()` or database statistics reset and are isolated to the connected database (shared catalogs like `pg_authid` or `pg_database` reflect accesses performed within the current database backend context).
3. **TOAST Index Visibility**: Indexes on `pg_toast` tables backing large system catalog entries (for example, `pg_rewrite` rules or `pg_statistic` extended stats) appear under `schemaname = 'pg_toast'`.

## 3. Diagnostic Queries and Operational Signals

### 3.1 Catalog Index Cache Hit Ratio

```sql
SELECT
    schemaname,
    relname,
    indexrelname,
    idx_blks_read,
    idx_blks_hit,
    CASE
        WHEN (idx_blks_hit + idx_blks_read) = 0 THEN 100.0
        ELSE round(100.0 * idx_blks_hit / (idx_blks_hit + idx_blks_read), 2)
    END AS hit_ratio_pct
FROM pg_statio_sys_indexes
WHERE (idx_blks_hit + idx_blks_read) > 0
ORDER BY idx_blks_read DESC
LIMIT 20;
```

### 3.2 Correlating Block Reads with Logical Scans

Joining `pg_statio_sys_indexes` with `pg_stat_sys_indexes` on `indexrelid` distinguishes between high scan frequency and poor index locality or bloat:

```sql
SELECT
    io.schemaname,
    io.relname,
    io.indexrelname,
    st.idx_scan,
    io.idx_blks_read,
    io.idx_blks_hit,
    pg_size_pretty(pg_relation_size(io.indexrelid)) AS index_size
FROM pg_statio_sys_indexes AS io
JOIN pg_stat_sys_indexes AS st
  ON st.indexrelid = io.indexrelid
WHERE io.idx_blks_read > 0
ORDER BY io.idx_blks_read DESC
LIMIT 15;
```

## 4. Failure Modes and Remediation Guidance

- **Catalog Index Bloat from Temporary Tables**: Workloads that repeatedly create and drop temporary tables churn `pg_class`, `pg_attribute`, and `pg_depend` indexes. Rising `idx_blks_read` alongside growing `pg_relation_size(indexrelid)` signals autovacuum lag on system catalogs; tune `autovacuum_vacuum_cost_limit` or run targeted `REINDEX SYSTEM` / `VACUUM ANALYZE` on affected catalogs during maintenance windows.
- **Shared Buffers Eviction Under Analytical Scans**: Bulk sequential scans or large user indexes can evict hot `pg_catalog` index pages from `shared_buffers`. Monitor `idx_blks_read` deltas across intervals (`delta_read / interval`) rather than lifetime ratios alone to spot transient eviction spikes.
- **Connection Storm Metadata Lookups**: Short-lived connections rebuild per-backend `relcache` and `catcache` entries on startup, spiking `idx_blks_hit` (and `idx_blks_read` if evicted) on `pg_class` and `pg_attribute` indexes; deploy transaction-level connection pooling (such as PgBouncer) to amortize catalog lookups.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify official PostgreSQL documentation URL resolution (`https://www.postgresql.org/docs/current/monitoring-stats.html`), and confirm column names match current PostgreSQL catalog definitions.
