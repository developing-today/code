# Research Supplement: PostgreSQL `contrib/pg_prewarm`

- **Batch**: `21513-b234` | **Track**: `H` (`H307`-`H309`)
- **Primary Source**: [PostgreSQL Documentation: F.31. pg_prewarm](https://www.postgresql.org/docs/current/pgprewarm.html)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. H307 -- Manual Relation Prewarming Modes

`contrib/pg_prewarm` eliminates cold-cache I/O storms after restarts or failovers by loading relation pages into the operating system page cache or PostgreSQL's `shared_buffers`.

- **Function Signature**:
  `pg_prewarm(regclass, mode text DEFAULT 'buffer', fork text DEFAULT 'main', first_block int8 DEFAULT NULL, last_block int8 DEFAULT NULL) RETURNS int8` (returns the number of blocks prewarmed).
- **Three Prewarm Modes**:
  - `prefetch`: Issues asynchronous OS prefetch hints (e.g., `posix_fadvise`) where supported; returns immediately without guaranteeing pages are resident yet.
  - `read`: Synchronously reads blocks into the OS buffer cache (portable across platforms without async prefetch support) without occupying PostgreSQL `shared_buffers`.
  - `buffer` (default): Reads blocks directly into PostgreSQL `shared_buffers`, ensuring immediate `shared hit` cache hits on subsequent queries.
- **Range and Fork Targeting**: Optional `fork` (`'main'`, `'fsm'`, `'vm'`) and `[first_block, last_block]` bounds let operators warm specific hot index/table segments without evicting unrelated working sets.

## 2. H308 -- `autoprewarm` Background Worker Architecture

When loaded via `shared_preload_libraries = 'pg_prewarm'` (requires server restart), PostgreSQL runs automatic buffer-pool state persistence across restarts:

- **Two-Worker Reload Model**:
  1. The `autoprewarm master` worker periodically dumps the list of resident `shared_buffers` pages to `$PGDATA/autoprewarm.blocks` (recording database OID, tablespace OID, `relfilenode`, fork number, and block number per line, preceded by the total page count).
  2. After a server restart, `autoprewarm master` reads and sorts `autoprewarm.blocks` and spawns a per-database `autoprewarm worker` sequentially (one database at a time) to reload the exact prior working set into `shared_buffers` before resuming periodic dumps.
- **Configuration Parameters (`postgresql.conf`)**:
  - `pg_prewarm.autoprewarm` (`boolean`, default `true`, restart-only): Controls whether the background worker starts automatically.
  - `pg_prewarm.autoprewarm_interval` (`integer`, default `300s`): Dump cadence. Setting `0` disables periodic dumps and writes `autoprewarm.blocks` only on clean server shutdown.
- **Administrative Functions**: `autoprewarm_start_worker()` launches the worker dynamically if disabled at boot; `autoprewarm_dump_now()` forces an immediate snapshot and returns the number of block records written.

## 3. H309 -- Operational Caveats and Spec-Gen Invariants

- **Clean Shutdown vs. Crash Recovery**: Setting `pg_prewarm.autoprewarm_interval = 0` avoids periodic write I/O but produces no up-to-date `autoprewarm.blocks` file if the server crashes abruptly; production clusters typically retain the default `300s` interval or call `autoprewarm_dump_now()` prior to planned maintenance.
- **Memory & Worker-Slot Budgeting**: `autoprewarm` consumes up to 2 background worker slots during startup reload (counted against `max_worker_processes`), and manual `pg_prewarm(..., 'buffer')` calls on relations larger than `shared_buffers` will thrash and evict earlier warmed pages.
- **Spec-Gen Invariants**: Any PostgreSQL restart-readiness or config validator enabling `autoprewarm` MUST verify: (1) `'pg_prewarm'` is present in `shared_preload_libraries`, (2) `max_worker_processes` leaves headroom for 2 `autoprewarm` workers, and (3) manual `pg_prewarm` scripts check relation size against `shared_buffers` before choosing `'buffer'` vs. `'read'`/`'prefetch'`.
