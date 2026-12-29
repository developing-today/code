# Research Supplement: PostgreSQL `pg_statio_all_tables` (Table-Level Block I/O Statistics)

- **Track / Slice**: Track H (H646-H648)
- **Batch**: `21513-b488` (`code-producer-seat`)
- **Base Commit**: `7e2bab0bca66e0c573155eb82582f36f86a46d5c`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _Chapter 27.2: The Cumulative Statistics System (`pg_statio_all_tables`, `pg_statio_sys_tables`, `pg_statio_user_tables`)_ ([postgresql.org/docs/current/monitoring-stats.html](https://www.postgresql.org/docs/current/monitoring-stats.html))

## 1. View Family and Granularity

While `pg_stat_all_tables` tracks logical scan and tuple activity, the **`pg_statio_*`** family measures **block-level shared-buffer I/O** for each relation in the current database:

- **`pg_statio_all_tables`**: one row per table in the current database, reporting disk block reads (`*_blks_read`) and shared buffer cache hits (`*_blks_hit`) across the table's heap, indexes, TOAST table, and TOAST index.
- **`pg_statio_sys_tables`**: filtered to system catalog tables only.
- **`pg_statio_user_tables`**: filtered to user tables only.
- **Companion views**: `pg_statio_all_indexes` (per-index block I/O) and `pg_statio_all_sequences` (per-sequence block I/O).

## 2. Counter Pairs Tracked Per Table

| Storage Fork                  | Disk Reads (`bigint`) | Shared-Buffer Hits (`bigint`) | Diagnostic Meaning                                                   |
| ----------------------------- | --------------------- | ----------------------------- | -------------------------------------------------------------------- |
| **Table heap**                | `heap_blks_read`      | `heap_blks_hit`               | Base table page fetches missing vs. hitting `shared_buffers`.        |
| **Table indexes (aggregate)** | `idx_blks_read`       | `idx_blks_hit`                | Sum of block reads/hits across all indexes on the table.             |
| **TOAST table**               | `toast_blks_read`     | `toast_blks_hit`              | Out-of-line oversized column storage (`jsonb`, `text`, `bytea`) I/O. |
| **TOAST index**               | `tidx_blks_read`      | `tidx_blks_hit`               | Lookup index I/O when dereferencing TOASTed chunks.                  |

## 3. Interpretation Caveats and Tuning Practices

1. **`*_blks_read` includes OS page cache hits**: A "disk block read" in `pg_statio_all_tables` means a miss in PostgreSQL's `shared_buffers` that issued a read request to the OS kernel -- it may still have been served from the Linux page cache without physical NVMe/disk latency. Pair with `track_io_timing = on` and cluster-wide `pg_stat_io` to measure actual I/O time.
2. **Isolate TOAST pressure**: Tables with large `jsonb` or document columns often look healthy on `heap_blks_hit` while suffering heavy `toast_blks_read` spikes when queries project wide columns unnecessarily.
3. **Measure deltas, not lifetime ratios**: Because counters accumulate since the last stats reset, compute per-interval deltas (`read` and `hit` differences over a fixed window) rather than all-time cache-hit percentages when diagnosing a live regression.
