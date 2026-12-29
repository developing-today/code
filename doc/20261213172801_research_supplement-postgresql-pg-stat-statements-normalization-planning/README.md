# Research Supplement: PostgreSQL `pg_stat_statements` -- Query Normalization & Planning Stats

- **Batch**: `21513-b119` (`code-producer-seat`)
- **Track / Cells**: Track H (`H154`-`H156`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL SQL planning and execution telemetry configuration, shared-memory bounds, and reset semantics from [PostgreSQL Documentation: `pg_stat_statements`](https://www.postgresql.org/docs/current/pgstatstatements.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Loading, `compute_query_id` & Tracking Scope

- **Shared Memory Preload**: `pg_stat_statements` MUST be loaded via `shared_preload_libraries = 'pg_stat_statements'` in `postgresql.conf` (requiring a server restart) because it allocates fixed shared memory for the query hash table, and requires `compute_query_id` (`auto` or `on`) to normalize queries by stripping literal constants into a canonical `queryid`.
- **`pg_stat_statements.max` (Default `5000`)**: Caps the maximum number of distinct `(userid, dbid, queryid)` entries tracked simultaneously. When the table fills, the least-executed entries are evicted (visible via `dealloc` counters in `pg_stat_statements_info`), so production instances with diverse workloads commonly raise `pg_stat_statements.max` (e.g., `10000`).
- **`pg_stat_statements.track` (`top` / `all` / `none`)**: Controls whether only top-level statements (`top`, default) or also nested statements inside functions/procedures (`all`) are tracked; `pg_stat_statements.track_utility` controls DDL/utility command tracking.

### 2.2 Planning Telemetry (`track_planning`) & Targeted Resets

- **`pg_stat_statements.track_planning` (Default `off`)**: Enables tracking of planning counts and durations (`plans`, `total_plan_time`, `min_plan_time`, `max_plan_time`). Disabled by default because measuring every plan adds measurable overhead on workloads with many fast, uncached queries.
- **Granular & Min/Max Resets**: `pg_stat_statements_reset(userid, dbid, queryid, minmax_only)` allows resetting either the entire table, a single statement/database/user slice, or -- with `minmax_only => true` -- clearing only `min_*` and `max_*` outliers without discarding cumulative call counts and totals.

## 3. Architecture & Operational Guardrails

| Hazard                                                        | Root Cause                                                                                          | Guardrail                                                                                              |
| ------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| Silent eviction of infrequent slow queries                    | Leaving `pg_stat_statements.max` at `5000` on workloads with dynamic SQL or many tenants            | Monitor `pg_stat_statements_info.dealloc` and raise `pg_stat_statements.max` when evictions climb      |
| Unexpected latency regression on OLTP primaries               | Enabling `pg_stat_statements.track_planning = on` globally without benchmarking fast-query overhead | Keep `track_planning = off` by default and enable selectively when diagnosing planner bottlenecks      |
| Loss of long-term cumulative baselines during incident triage | Calling `SELECT pg_stat_statements_reset()` with no arguments                                       | Prefer periodic delta snapshots or `minmax_only => true` resets instead of wiping all cumulative stats |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`pg_stat_statements` -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/pgstatstatements.html)
