# Research Supplement: PostgreSQL `pg_prewarm` -- Manual Prewarming & `autoprewarm` Persistence

- **Batch**: `21513-b186` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H244`-`H246`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [PostgreSQL Documentation: F.31. `pg_prewarm`](https://www.postgresql.org/docs/current/pgprewarm.html) and [PIGSTY Extension Reference: `pg_prewarm`](https://pigsty.io/ext/e/pg_prewarm/), detailing on-demand relation prewarming and automatic `shared_buffers` restoration across server restarts.

## 2. Manual Prewarming Modes (`H244`)

The `pg_prewarm(regclass, mode text DEFAULT 'buffer', fork text DEFAULT 'main', first_block int8 DEFAULT NULL, last_block int8 DEFAULT NULL)` function returns the number of prewarmed blocks (`int8`) and supports three modes:

- **`prefetch`**: Issues asynchronous prefetch requests to the operating system (where supported) without loading blocks into PostgreSQL `shared_buffers`.
- **`read`**: Synchronously reads the requested block range into the OS page cache, guaranteeing blocks are resident in OS cache on return.
- **`buffer` (default)**: Reads blocks directly into PostgreSQL's own `shared_buffers` pool, eliminating both disk and OS-to-PG copy latency for immediate queries.

## 3. Automatic Restart Restoration (`autoprewarm`) (`H245`)

- **Preload configuration**: Adding `pg_prewarm` to `shared_preload_libraries` in `postgresql.conf` launches a background worker controlled by `pg_prewarm.autoprewarm` (default `true`, server-start only) and `pg_prewarm.autoprewarm_interval` (default `300s`; setting `0` dumps only at server shutdown).
- **`autoprewarm.blocks` lifecycle**: The background worker periodically records the list of resident `shared_buffers` blocks to `autoprewarm.blocks` in the data directory. After a restart, two background workers automatically reload those saved blocks back into `shared_buffers` to avoid cold-cache latency spikes.

## 4. On-Demand Control Functions (`H246`)

- **`autoprewarm_dump_now()`**: Immediately writes current `shared_buffers` state to `autoprewarm.blocks` and returns the number of records written -- useful right before a planned maintenance restart when periodic dumping is disabled (`interval = 0`).
- **`autoprewarm_start_worker()`**: Launches the main `autoprewarm` worker dynamically if it was not started at server boot.

## 5. Actionable Engineering Takeaways

1. **Enable `shared_preload_libraries = 'pg_prewarm'` on latency-sensitive OLTP primaries**: Cuts post-restart and post-failover cold-cache tail latency automatically without manual warm-up scripts.
2. **Use `pg_prewarm.autoprewarm_interval = 0` + `autoprewarm_dump_now()` before planned restarts on write-heavy disks**: Eliminates periodic dump I/O while preserving exact buffer state for planned maintenance.
3. **Scope manual `pg_prewarm(..., 'buffer')` calls to hot indexes and lookup tables**: Prewarming relations larger than `shared_buffers` simply evicts earlier pages from the pool.

## 6. References

- [PostgreSQL Documentation: F.31. `pg_prewarm` -- preload relation data into buffer caches](https://www.postgresql.org/docs/current/pgprewarm.html)
- [PIGSTY Extension Catalog: `pg_prewarm` Usage & GUC Reference](https://pigsty.io/ext/e/pg_prewarm/)
