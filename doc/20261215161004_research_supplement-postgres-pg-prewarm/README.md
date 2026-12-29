# PostgreSQL `contrib/pg_prewarm`: Buffer Cache Preloading and `autoprewarm`

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b213` / Track H (`H280`-`H282`)
- **Primary Reference**: PostgreSQL Documentation, _Appendix F.31: `pg_prewarm` -- preload relation data into buffer caches_ (`https://www.postgresql.org/docs/current/pgprewarm.html`).

## 1. Purpose and Manual Prewarming API

The `pg_prewarm` contrib module preloads relation blocks into either the operating system page cache or PostgreSQL's shared buffer pool to mitigate cold-cache latency after restarts or failovers.

Primary SQL function signature:

```sql
pg_prewarm(
    regclass,
    mode text default 'buffer',
    fork text default 'main',
    first_block int8 default null,
    last_block int8 default null
) RETURNS int8
```

- **Arguments**:
  - `regclass`: Target relation to prewarm.
  - `mode`: One of three prewarming methods -- `prefetch` (asynchronous OS prefetch if supported), `read` (synchronous read into the OS buffer cache), or `buffer` (default; reads blocks directly into PostgreSQL shared buffers).
  - `fork`: Relation fork to preload (default `'main'`).
  - `first_block` / `last_block`: Inclusive block range (`NULL` for `first_block` means block `0`; `NULL` for `last_block` means through the final block of the relation).
- **Return Value**: Total count (`int8`) of blocks prewarmed.

## 2. Automatic Prewarm (`autoprewarm`) Background Workers

When loaded via `shared_preload_libraries = 'pg_prewarm'`, `pg_prewarm` runs a background worker that periodically snapshots the block identifiers currently resident in shared buffers to a file named `autoprewarm.blocks`. Upon server restart, it uses **2 background workers** to reload those recorded blocks back into shared buffers.

Control functions:

- `autoprewarm_start_worker() RETURNS void`: Manually launches the main `autoprewarm` worker if automatic startup was disabled at server start.
- `autoprewarm_dump_now() RETURNS int8`: Immediately writes the current shared buffer contents to `autoprewarm.blocks` and returns the number of records written.

## 3. Configuration Parameters (`postgresql.conf`)

- **`pg_prewarm.autoprewarm` (`boolean`, default `on`)**: Enables or disables the automatic prewarm background worker; can only be changed at server start.
- **`pg_prewarm.autoprewarm_interval` (`integer`, default `300s`)**: Interval between periodic dumps of `autoprewarm.blocks`. Setting `0` disables periodic dumps and writes `autoprewarm.blocks` only during server shutdown.

## 4. Spec-Gen and Verification Implications

- Database restart and failover SLO specs should pair `shared_preload_libraries = 'pg_prewarm'` with explicit `autoprewarm_interval` bounds (avoiding `0` when crash-recovery warmups are required, since `0` dumps only on clean shutdown) and verify `pg_prewarm()` block counts against `pg_buffercache` residency metrics.
- **Primary Reference**: PostgreSQL Documentation, _Appendix F.31: `pg_prewarm` -- preload relation data into buffer caches_ (`https://www.postgresql.org/docs/current/pgprewarm.html`).
