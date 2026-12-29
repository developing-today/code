# Research Supplement: PostgreSQL -- `pg_prewarm` & `autoprewarm` Buffer Cache Preloading

- **Batch**: `21513-b135` (`code-producer-seat`)
- **Track / Cells**: Track H (`H175`-`H177`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes manual relation prewarming modes, `autoprewarm` background-worker persistence, and cache-eviction boundaries from [PostgreSQL Documentation: F.31. `pg_prewarm`](https://www.postgresql.org/docs/current/pgprewarm.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Manual Prewarming (`prefetch`, `read`, `buffer`)

- **Function Signature**: `pg_prewarm(regclass, mode text default 'buffer', fork text default 'main', first_block int8 default null, last_block int8 default null) RETURNS int8` loads a specified relation fork (`main`, `fsm`, `vm`) and optional block range (`NULL` defaults to `0` through the final block) and returns the count of prewarmed blocks.
- **Three Loading Modes**:
  - `prefetch`: issues asynchronous prefetch requests into the OS page cache (errors if the OS/build lacks async prefetch support).
  - `read`: synchronously reads blocks into the OS page cache (portable across all platforms/builds, though typically slower than `prefetch`).
  - `buffer` (default): reads blocks directly into PostgreSQL's `shared_buffers`.
- **No Pinning or Eviction Protection**: Prewarmed blocks receive no special eviction protection. Prewarming more blocks than fit in `shared_buffers` (for `buffer`) or OS RAM (for `read`/`prefetch`) evicts earlier lower-numbered blocks as higher-numbered blocks are loaded, and concurrent workload traffic can immediately evict prewarmed pages.

### 2.2 Automatic Prewarming (`autoprewarm`)

- **Dump and Two-Worker Reload**: Adding `pg_prewarm` to `shared_preload_libraries` starts a background worker (`pg_prewarm.autoprewarm = true`) that periodically writes the list of resident `shared_buffers` blocks to `$PGDATA/autoprewarm.blocks` every `pg_prewarm.autoprewarm_interval` (default `300s`; `0` dumps only at clean shutdown). After restart, **two background workers** reload those saved blocks automatically (`autoprewarm_dump_now()` forces an immediate dump).

## 3. Architecture & Operational Guardrails

| Hazard                                                     | Root Cause                                                                     | Guardrail                                                                                                                                                       |
| ---------------------------------------------------------- | ------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Cold-cache latency cliff after planned failover or restart | Restarting PostgreSQL without `pg_prewarm` in `shared_preload_libraries`       | Enable `pg_prewarm` in `shared_preload_libraries` with `autoprewarm_interval = 300` so hot working sets reload automatically via background workers             |
| Self-eviction during manual prewarm                        | Calling `pg_prewarm(..., 'buffer')` on tables larger than `shared_buffers`     | Bound manual `buffer` prewarming to hot indexes/tables smaller than `shared_buffers`, or use `prefetch`/`read` when targeting larger OS page-cache working sets |
| Non-portable operational scripts                           | Hardcoding `mode => 'prefetch'` on platforms without OS async prefetch support | Detect platform support or fall back to `read` / `buffer` mode in maintenance runbooks                                                                          |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [F.31. `pg_prewarm` -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/pgprewarm.html)
