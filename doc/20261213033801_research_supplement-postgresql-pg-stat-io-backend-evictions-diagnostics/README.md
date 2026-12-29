# Research Supplement: PostgreSQL `pg_stat_io` & Backend I/O Diagnostics

- **Batch**: `21513-b92` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H118`-`H120`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL's `pg_stat_io` cumulative statistics view (introduced in PostgreSQL 16 and expanded through PostgreSQL 17-18) from [PostgreSQL Documentation -- Section 27.2: The Cumulative Statistics System](https://www.postgresql.org/docs/current/monitoring-stats.html) and [PostgreSQL pg_stat_io: Reading I/O by Backend Type -- JusDB](https://www.jusdb.com/blog/postgresql-pg-stat-io-io-by-backend). It documents how to diagnose `shared_buffers` pressure, background writer lag, ring-buffer reuse, and `temp_buffers` sizing, while noting what `pg_stat_io` does not measure.

## 2. Primary Specification & Grounded Mechanics

### 2.1 View Granularity: `(backend_type, object, context)`

`pg_stat_io` exposes one row per valid combination of three dimensions (omitting nonsensical combinations):

- **`backend_type`**: Process class performing the I/O, such as `client backend`, `checkpointer`, `background writer`, `autovacuum worker`, or `walsender`.
- **`object`**: Target I/O object -- `relation`, `temp relation`, and (starting in PostgreSQL 18) `wal`.
- **`context`**: Buffer-management strategy -- `normal` (shared buffer pool), `vacuum`, `bulkread`, `bulkwrite` (bounded ring buffers), and (starting in PostgreSQL 18) `init`.

### 2.2 Core Counters & Timing Caveats

- **`hits` vs `reads` vs `evictions` vs `reuses`**:
  - `hits`: Requested block was already present in a shared buffer.
  - `evictions`: A shared buffer was reclaimed from its current block to hold a different block (flushing it first if dirty). High `evictions` in `context = 'normal'` can indicate `shared_buffers` is undersized.
  - `reuses`: A buffer already inside a `bulkread`, `bulkwrite`, or `vacuum` ring buffer was reused rather than evicting general `shared_buffers`.
- **OS Page Cache Caveat**: A `read` in `pg_stat_io` means a miss in PostgreSQL's shared buffers; the OS kernel may still serve that read from the kernel page cache without hitting physical disk.
- **`track_io_timing`**: Timing columns (`read_time`, `write_time`, `extend_time`, `fsync_time`) remain at zero unless `track_io_timing = on`.
- **PG 17 Migration Note**: PostgreSQL 17 removed `buffers_backend` from `pg_stat_bgwriter`, making `pg_stat_io` the primary view for observing client-backend writes.

### 2.3 Interpreting Pressure Signals & Blind Spots

- **Client Backend Normal Writes**: Most `relation` writes in `context = 'normal'` should be performed by `checkpointer` and `background writer`. A large share of normal writes from `client backend` points to undersized `shared_buffers`, aggressive checkpoint pacing, or an under-tuned background writer.
- **Temporary Tables (`object = 'temp relation'`)**: High `evictions` and `writes` on `temp relation` indicate session temporary tables outgrowing `temp_buffers`.
- **What `pg_stat_io` Does NOT Track**: Sort and hash spills to temporary files (`work_mem` exhaustion) are **not** counted in `pg_stat_io` -- inspect `pg_stat_database.temp_bytes`, `pg_stat_statements`, or `log_temp_files = 0` for those. Relation I/O that bypasses shared buffers (e.g., moving a table between tablespaces) is also excluded.

## 3. Diagnostic Guardrails

| Signal in `pg_stat_io`                                                                     | Likely Cause                                                  | Action / Verification                                                                                                  |
| ------------------------------------------------------------------------------------------ | ------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| High `client backend` `writes` + `evictions` (`object = 'relation'`, `context = 'normal'`) | `shared_buffers` pressure or `bgwriter` falling behind        | Compare hit ratio and delta writes over a fixed window; tune `shared_buffers`, `bgwriter_lru_maxpages`, or checkpoints |
| High `temp relation` `evictions` / `writes`                                                | Temporary tables exceeding `temp_buffers`                     | Raise `temp_buffers` in sessions before their first temp table creation                                                |
| All `*_time` columns equal `0`                                                             | `track_io_timing` is disabled                                 | Enable `track_io_timing = on` (after checking clock-read overhead on the host)                                         |
| High disk spill despite quiet `pg_stat_io`                                                 | `work_mem` sort/hash temp files (not tracked by `pg_stat_io`) | Correlate with `pg_stat_database.temp_bytes` and `log_temp_files`                                                      |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Documentation: 27.2. The Cumulative Statistics System -- PostgreSQL](https://www.postgresql.org/docs/current/monitoring-stats.html)
- [PostgreSQL pg_stat_io: Reading I/O by Backend Type -- JusDB](https://www.jusdb.com/blog/postgresql-pg-stat-io-io-by-backend)
