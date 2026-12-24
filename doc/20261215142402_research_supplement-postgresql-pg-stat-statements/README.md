# PostgreSQL `contrib/pg_stat_statements`: Shared-Memory Preload, Normalized `queryid` Tracking, and Reset Semantics

- **Batch**: `21513-b209` (Track H, items `H274`-`H276`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**: [PostgreSQL Documentation -- Appendix F.34 `pg_stat_statements`](https://www.postgresql.org/docs/current/pgstatstatements.html)

## 1. Shared-Memory Preload and Extension Activation (`H274`)

`pg_stat_statements` records planning and execution statistics for normalized SQL statements across a PostgreSQL cluster.

- **Server-start requirement**: Because the module allocates fixed shared memory, `pg_stat_statements` MUST be listed in `shared_preload_libraries` in `postgresql.conf` (requiring a server restart), with `compute_query_id = on` (or `auto`) so queries receive deterministic `bigint` `queryid` hashes.
- **Per-database SQL interface**: Views (`pg_stat_statements`, `pg_stat_statements_info`) and utility functions (`pg_stat_statements_reset`, `pg_stat_statements(showtext boolean)`) are installed per database via `CREATE EXTENSION pg_stat_statements`.

## 2. Core Configuration GUCs and Eviction Visibility (`H275`)

| GUC Parameter                       | Default | Scope & Operational Effect                                                                                                         |
| ----------------------------------- | ------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| `pg_stat_statements.max`            | `5000`  | Server-start only; maximum distinct statements tracked before least-executed entries are evicted.                                  |
| `pg_stat_statements.track`          | `top`   | Superuser-adjustable; `top` (client-issued only), `all` (includes nested function statements), or `none`.                          |
| `pg_stat_statements.track_utility`  | `on`    | Superuser-adjustable; controls tracking of non-DML commands (commands other than `SELECT`, `INSERT`, `UPDATE`, `DELETE`, `MERGE`). |
| `pg_stat_statements.track_planning` | `off`   | Enables planning-time counters (`min_plan_time`, `max_plan_time`, `mean_plan_time`); adds overhead when enabled.                   |
| `pg_stat_statements.save`           | `on`    | `postgresql.conf` only; persists collected statistics across clean server restarts.                                                |

- The single-row `pg_stat_statements_info` view exposes module-level health, including how many times entries were evicted when distinct statements exceeded `pg_stat_statements.max`.

## 3. Targeted Reset and Min/Max Reset Semantics (`H276`)

`pg_stat_statements_reset(userid Oid, dbid Oid, queryid bigint, minmax_only boolean)` returns `timestamp with time zone` and supports scoped resets rather than wiping the entire cluster table:

- Passing specific `userid`, `dbid`, or `queryid` arguments clears only matching rows (restricted to superusers by default unless explicitly granted via `GRANT`).
- Setting `minmax_only => true` resets only min/max timing watermarks (such as `min_plan_time` / `max_plan_time` and execution extrema) without discarding cumulative `calls` or total execution time.

## 4. Operational Audit Checklist

- Monitor `dealloc` in `pg_stat_statements_info`; sustained evictions indicate `pg_stat_statements.max` is undersized or literals are bypassing parameterization.
- Snapshot `queryid`, `calls`, `total_exec_time`, `shared_blks_hit`/`shared_blks_read`, and `temp_blks_written` before and after schema or index changes.
