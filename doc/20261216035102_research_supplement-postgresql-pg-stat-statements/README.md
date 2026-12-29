# Research Supplement: PostgreSQL `contrib/pg_stat_statements` (H310-H312)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track H (`H310`-`H312`)
- **Batch / Seat**: `21513-b236` (`offset-producer-seat`)
- **Primary Source**:
  - PostgreSQL Documentation (`F.31. pg_stat_statements`): https://www.postgresql.org/docs/current/pgstatstatements.html

## 1. Activation, Shared Memory, and View Surface

`pg_stat_statements` tracks SQL planning and execution statistics across all databases in a PostgreSQL cluster using a single server-wide shared-memory hash table.

- **Preload requirement**: The module must be listed in `shared_preload_libraries = 'pg_stat_statements'` in `postgresql.conf`, which requires a server restart because it allocates fixed shared memory at startup.
- **Per-database registration**: Running `CREATE EXTENSION pg_stat_statements` in a database installs the `pg_stat_statements` view, the `pg_stat_statements_info` view, and the `pg_stat_statements_reset()` function (restricted to superusers by default; supports optional `minmax_only` reset mode to clear only min/max timing extremes without wiping cumulative counters).
- **Query ID dependency**: Entries are keyed by `(userid, dbid, queryid)` where `queryid` is an internal hash of the post-parse-analysis query tree (normalizing literal constants). `compute_query_id` must be `on` or `auto` (the default) for `pg_stat_statements` to populate entries.

## 2. Key Configuration Parameters

- `pg_stat_statements.max` (integer, default `5000`, restart-only): Maximum number of distinct statements tracked. Fixed shared memory proportional to `max` is allocated at server start even if `pg_stat_statements.track` is set to `none`.
- `pg_stat_statements.track` (`top` | `all` | `none`, default `top`): `top` tracks only top-level client statements; `all` also tracks nested statements executed inside functions and procedures; `none` disables collection.
- `pg_stat_statements.track_utility` (boolean, default `on`): Controls whether non-DML utility commands (`CREATE`, `VACUUM`, `SET`, etc.) are recorded.
- `pg_stat_statements.track_planning` (boolean, default `off`): Enables separate planning counters and timing metrics (`plans`, `total_plan_time`, `min_plan_time`, `max_plan_time`, `mean_plan_time`), at the cost of extra overhead on heavily planned workloads.
- `pg_stat_statements.save` (boolean, default `on`): Persists accumulated statistics across clean server shutdowns and restarts.

## 3. Core Metrics and Eviction Diagnostics

- **Execution and I/O columns**: `calls`, `rows`, planning/execution `min`/`max`/`mean`/`total` times, and buffer counters (`shared_blks_hit`, `shared_blks_read`, `shared_blks_dirtied`, `shared_blks_written`, plus local and temp block counters) allow pinpointing CPU-bound vs. I/O-bound query templates.
- **Hash table eviction (`dealloc`)**: When the number of distinct normalized queries exceeds `pg_stat_statements.max`, PostgreSQL discards information about the least-executed statements. The single-row view `pg_stat_statements_info` exposes `dealloc` (cumulative eviction count) and `stats_reset` (timestamp of last full reset). A steadily rising `dealloc` indicates `pg_stat_statements.max` is undersized or dynamic SQL is generating unparameterized query shapes.

## 4. Spec-Gen Design Implications

1. **Observability readiness checks**: Specs for PostgreSQL telemetry collectors should verify both `shared_preload_libraries` inclusion and `compute_query_id` state before assuming `pg_stat_statements` rows will appear.
2. **Churn detection**: Alerting or capacity specs should sample `pg_stat_statements_info.dealloc` alongside top-N query snapshots so silently evicted tail queries do not skew regression analysis.
3. **Restart vs. reload boundary**: Treat changes to `shared_preload_libraries` and `pg_stat_statements.max` as maintenance-window restarts, whereas `track`, `track_utility`, and `track_planning` can be tuned dynamically.
