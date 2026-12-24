# Research Supplement: PostgreSQL `pg_stat_io` -- Per-Backend I/O Context & Eviction Observability

- **Batch**: `21513-b175` (`code-producer-seat`)
- **Track / Cells**: Track H (`H229`-`H231`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the [PostgreSQL Cumulative Statistics System documentation (`pg_stat_io`)](https://www.postgresql.org/docs/current/monitoring-stats.html) along with operational analyses of `pg_stat_io` across PostgreSQL 16-18 ([pganalyze](https://pganalyze.com/blog/pg-stat-io), [JusDB](https://www.jusdb.com/blog/postgresql-pg-stat-io-io-by-backend), and [Chat2DB](https://chat2db.ai/resources/blog/postgres-pg-stat-io-guide)), covering how to diagnose `shared_buffers` pressure, dirty-page write attribution, and ring-buffer activity.

## 2. Three-Dimensional I/O Matrix (`H229`)

- **Row granularity**: Introduced in PostgreSQL 16, `pg_stat_io` exposes one row per `(backend_type, object, context)` combination with cumulative counters (`reads`, `writes`, `extends`, `hits`, `evictions`, `reuses`, `writebacks`, `fsyncs`, and timing columns).
- **Key `context` values**:
  - `normal`: Regular shared-buffer operations (where most relation writes should come from `checkpointer` and `background writer` rather than `client backend`).
  - `bulkread`: Large sequential scans cycling through a 256 kB ring buffer to avoid flushing hot pages out of `shared_buffers`.
  - `bulkwrite`: `COPY` and `CREATE TABLE AS` using a 16 MB ring buffer (capped at 1/8 of `shared_buffers`).
  - `vacuum`: `VACUUM` / `ANALYZE` using a ring sized by `vacuum_buffer_usage_limit` (default 256 kB in PG 16, 2 MB in PG 18, capped at 1/8 of `shared_buffers`).
- **Evolution in PG 17-18**: PostgreSQL 17 removed legacy `buffers_backend` from `pg_stat_bgwriter` in favor of `pg_stat_io`; PostgreSQL 18 replaced `op_bytes` with `read_bytes`/`write_bytes`/`extend_bytes`, added WAL rows (`init` context), and introduced `pg_stat_get_backend_io()`.

## 3. Diagnosing `evictions` vs `reuses` & Context-Scoped Hit Ratios (`H230`)

- **Shared-buffer pressure (`normal` context)**: Sustained high `evictions` and `writes` under `client backend` / `normal` mean user queries are evicting dirty pages synchronously because `shared_buffers` is too small for the active working set or background writers are falling behind.
- **Ring-buffer `reuses` (`bulkread`, `bulkwrite`, `vacuum`)**: High `reuses` and low cache hit ratios in `bulkread` or `vacuum` are expected by design -- the ring buffer intentionally isolates one-pass scans from polluting the main cache. Traditional `pg_stat_database` hit ratios blend these together, whereas `pg_stat_io` lets you compute `hits / (hits + reads)` specifically for `client backend` / `normal`.
- **Temp relation rows**: High `evictions` and `writes` on `temp relation` objects indicate session temporary tables outgrowing `temp_buffers`.

## 4. Timing Overhead & Blind Spots (`H231`)

- **`track_io_timing` requirement**: Timing columns (`read_time`, `write_time`, `fsync_time`) stay at zero unless `track_io_timing = on` (a SIGHUP parameter requiring no restart; verify clock overhead with `pg_test_timing` first).
- **What `pg_stat_io` excludes**: Relation I/O that bypasses shared buffers (such as moving tables across tablespaces) and temporary files from sorts/hashes (`work_mem` spills) do not appear in `pg_stat_io` -- pair it with `pg_stat_database` (`temp_files`/`temp_bytes`) and `log_temp_files`. Also note that a `read` in `pg_stat_io` may still be served from the OS page cache rather than physical disk.

## 5. Actionable Engineering Takeaways

1. **Alert on `client backend` / `normal` `writes` and `evictions`, not aggregate hit ratios**: Separates real `shared_buffers` starvation from harmless `bulkread`/`vacuum` ring activity.
2. **Enable `track_io_timing = on` after verifying `pg_test_timing` latency**: Unlocks millisecond-level attribution across `checkpointer`, `autovacuum worker`, and `client backend`.
3. **Monitor `pg_stat_database` temp spills alongside `pg_stat_io`**: Covers sort/hash spills that intentionally bypass `pg_stat_io`.

## 6. References

- [PostgreSQL Documentation: 27.2. The Cumulative Statistics System (`pg_stat_io`)](https://www.postgresql.org/docs/current/monitoring-stats.html)
- [pganalyze: Postgres 16 Cumulative I/O Statistics with `pg_stat_io`](https://pganalyze.com/blog/pg-stat-io)
- [JusDB: PostgreSQL `pg_stat_io` -- Reading I/O by Backend Type (PG 16-18)](https://www.jusdb.com/blog/postgresql-pg-stat-io-io-by-backend)
- [Chat2DB: Postgres `pg_stat_io` Guide](https://chat2db.ai/resources/blog/postgres-pg-stat-io-guide)
