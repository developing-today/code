# Research Supplement: PostgreSQL `pg_stat_recovery_prefetch` (H622-H624)

- **Batch / Track**: `21513-b470` / Track H (`H622-H624`)
- **Primary Sources**:
  - PostgreSQL Documentation: The Cumulative Statistics System (`https://www.postgresql.org/docs/current/monitoring-stats.html`)
  - PostgreSQL Source Code: `xlogprefetcher.c` (`https://doxygen.postgresql.org/xlogprefetcher_8c.html`)
  - pgPedia: `pg_stat_recovery_prefetch` (`https://pgpedia.info/p/pg_stat_recovery_prefetch.html`)
  - Engineering Analysis: `recovery_prefetch` GUCs (`https://thebuild.com/blog/all-your-gucs-in-a-row-recovery_prefetch/`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Prefetch Pipeline

Added in **PostgreSQL 15**, `pg_stat_recovery_prefetch` is a single-row dynamic statistics view reporting how the WAL startup process prefetches data blocks ahead of recovery/standby replay via `posix_fadvise(WILLNEED)`.

As replay requests each WAL record, the prefetcher decodes ahead in the WAL stream, inspects main-fork block references (free-space and visibility map forks are skipped), and either issues asynchronous read-ahead advice, records a shared-buffer hit (caching the buffer hint so replay skips a mapping-table lookup), or classifies why prefetching was skipped.

## 2. Exact View Columns (10 Columns)

From `pg_stat_get_recovery_prefetch()` in `xlogprefetcher.c`:

| Column           | Type          | Meaning                                                                                                                                                                    |
| ---------------- | ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `stats_reset`    | `timestamptz` | Time at which these statistics were last reset                                                                                                                             |
| `prefetch`       | `bigint`      | Blocks for which `posix_fadvise(WILLNEED)` read-ahead was issued                                                                                                           |
| `hit`            | `bigint`      | Blocks already resident in `shared_buffers`                                                                                                                                |
| `skip_init`      | `bigint`      | Blocks skipped because the WAL record will zero-initialize them                                                                                                            |
| `skip_new`       | `bigint`      | Blocks skipped because the relation is not yet created, past current EOF, or pending truncation (guarded by `XLogPrefetcherFilter` to avoid reading reused relfilenumbers) |
| `skip_fpw`       | `bigint`      | Blocks skipped because the WAL record carries a full-page image (FPW)                                                                                                      |
| `skip_rep`       | `bigint`      | Blocks skipped because they match one of the last four looked-up blocks                                                                                                    |
| `wal_distance`   | `integer`     | Current WAL lookahead distance in bytes                                                                                                                                    |
| `block_distance` | `integer`     | Current lookahead distance in block references                                                                                                                             |
| `io_depth`       | `integer`     | Estimated in-flight prefetch requests (capped by `maintenance_io_concurrency`)                                                                                             |

## 3. Tuning Interactions and Operational Notes

- **Dual lookahead cap**: Lookahead stops at either `4 * maintenance_io_concurrency` block references or `wal_decode_buffer_size` (default `512kB`), whichever is reached first. Setting `maintenance_io_concurrency = 0` effectively disables prefetching.
- **Last-value retention**: If `recovery_prefetch` is enabled and later disabled, `pg_stat_recovery_prefetch` continues displaying the last collected counters until statistics are reset.

## 4. Specification and Design Implications for `developing-today/code`

1. **Exhaustive Skip-Reason Telemetry**: Lookahead prefetchers should expose mutually exclusive counters for every skip reason (`skip_fpw`, `skip_init`, `skip_new`, `skip_rep`) alongside current queue depth (`io_depth`) so operators can diagnose why lookahead saturates before hitting buffer limits.
2. **Hazard Filters for Reused Identifiers**: Lookahead past create/extend/truncate log records must hold a filter barrier (`filter_until_replayed`) so speculative reads never touch uninitialized or reused storage files.
