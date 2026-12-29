# Track H Supplement (H70-H72): PostgreSQL pg_stat_statements -- Shared Memory Sizing, Evictions & I/O Timing

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Databases, Storage Engines, SQL & Indexing) -- `H70`, `H71`, `H72`
- **Created**: 2026-12-12T10:00:00Z

## 1. Scope & Motivation

Slow-query logs (`log_min_duration_statement`) capture individual outliers but
miss high-frequency queries that consume the majority of database CPU and I/O
at 2-5 ms per call. PostgreSQL's `pg_stat_statements` extension aggregates
normalized execution (and optional planning) statistics in shared memory across
all databases, making it the primary lens for identifying cumulative workload
bottlenecks.

## 2. Configuration & Key Views (`H70`)

| Parameter / View                                | Default / Behavior                         | Operational Role                                                                                       |
| ----------------------------------------------- | ------------------------------------------ | ------------------------------------------------------------------------------------------------------ |
| **`shared_preload_libraries`**                  | Must include `'pg_stat_statements'`        | Required at server start because the module allocates fixed shared memory                              |
| **`pg_stat_statements.max`**                    | `5000` normalized statements               | Sets hash-table capacity; proportional to shared-memory footprint                                      |
| **`pg_stat_statements_info`**                   | Single-row view (`dealloc`, `stats_reset`) | Tracks how many times least-executed statements were evicted when capacity was exceeded                |
| **`pg_stat_statements.track`**                  | `top` (alternatives: `all`, `none`)        | `top` tracks client-issued statements; `all` also tracks statements nested inside functions/procedures |
| **`pg_stat_statements.track_planning`**         | `off`                                      | When enabled, populates `plans`, `total_plan_time`, `mean_plan_time`, and `stddev_plan_time`           |
| **`pg_stat_statements.track_utility` / `save`** | `on` / `on`                                | Tracks DDL/utility commands and persists statistics across clean server shutdowns                      |

Key diagnostic metrics:

- **Buffer Cache Hit Ratio**: Compare `shared_blks_hit` against
  `shared_blks_read` per query to separate CPU-bound scans from disk-bound reads.
- **Block I/O Timing**: `shared_blk_read_time` and `shared_blk_write_time` are
  only populated when PostgreSQL's global `track_io_timing = on` is enabled.

Primary references:

- PostgreSQL Official Documentation -- `pg_stat_statements`: https://www.postgresql.org/docs/current/pgstatstatements.html

## 3. Production Pitfalls & Caveats (`H71`)

- **Silent Eviction Churn**: If `pg_stat_statements_info.dealloc` climbs
  steadily, dynamic SQL with varying `IN (...)` list lengths or unparameterized
  literals is thrashing the hash table; raise `pg_stat_statements.max` (e.g.,
  `10000`) and parameterize array predicates (`= ANY($1)`).
- **Overhead of `track_planning = on` and `track = all`**: Planning-time
  tracking and nested-statement tracking add measurable per-call overhead on
  ultra-high-QPS OLTP workloads; benchmark before enabling globally.
- **Cumulative Counters Need Delta Snapshots**: `pg_stat_statements` counters
  accumulate since the last reset. Taking periodic delta snapshots in a
  monitoring scraper avoids calling `pg_stat_statements_reset()` during live
  incidents and preserves long-term baselines.

## 4. Query Diagnostics Guidelines for ID (`H72`)

1. **Preload `pg_stat_statements` in Every Production & Staging Cluster**:
   Enable `shared_preload_libraries = 'pg_stat_statements'`, `track_io_timing = on`,
   and alert when `pg_stat_statements_info.dealloc` increases.
2. **Rank Workloads by Total Time, Mean Time, and Block Reads**: Triage top
   queries by `total_exec_time` (aggregate cost), `stddev_exec_time` (tail
   variance), and `shared_blks_read` (I/O pressure) before adding indexes.
3. **Use `= ANY($1)` Instead of Variable-Length `IN (...)` Lists**: Keep query
   fingerprints stable so `pg_stat_statements` aggregates all calls under a
   single `queryid` without triggering evictions.
