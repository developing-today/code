# Research Supplement: PostgreSQL `contrib/postgres_fdw` Pushdown, Batching, and Async Scans (H316-H318)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track H (`H316`-`H318`)
- **Batch / Seat**: `21513-b240` (`code-producer-seat`)
- **Primary Sources**:
  - PostgreSQL Documentation (`F.40. postgres_fdw`): https://www.postgresql.org/docs/current/postgres-fdw.html
  - `postgres_fdw` Options and Optimization Reference: https://pigsty.io/ext/e/postgres_fdw/

## 1. Remote Query Optimization and Pushdown

`postgres_fdw` accesses tables on external PostgreSQL servers and minimizes network transfer by pushing `WHERE` predicates, column projections, same-server `JOIN`s, aggregates, `ORDER BY`, and `LIMIT`/`OFFSET` clauses to the remote server whenever expressions use built-in immutable functions/operators (or functions from extensions explicitly listed in the server's `extensions` option, which must exist and behave identically on both local and remote servers). Use `EXPLAIN VERBOSE` locally to inspect the exact remote SQL sent.

## 2. Key Performance and Connection Options

Most tuning options can be set at the foreign server level and overridden per foreign table:

- **`use_remote_estimate`** (boolean, default `false`): When `true`, issues remote `EXPLAIN` calls during planning to obtain accurate remote row/cost estimates instead of local defaults (`fdw_startup_cost` default `100`, `fdw_tuple_cost` default `0.2`), trading extra planning round trips for better join plans.
- **`fetch_size`** (integer, default `100`): Number of rows fetched per cursor batch on remote reads; increasing `fetch_size` reduces network round trips on large scans at the cost of higher memory per cursor.
- **`batch_size`** (integer, default `1`): Number of rows grouped into each remote `INSERT` batch (capped internally by PostgreSQL's parameter limit divided by column count).
- **`async_capable`** (boolean, default `false`): Enables asynchronous execution so multiple foreign child scans under an `Append` node (such as sharded foreign partitions across multiple servers) execute concurrently rather than serially.
- **`keep_connections`** (boolean, server-only, default `on`): Reuses established remote libpq connections across queries within the local session; setting `off` closes remote connections at transaction end.
- **`updatable` / `truncatable`** (boolean, default `true`): Controls whether `INSERT`/`UPDATE`/`DELETE` and `TRUNCATE` are permitted against foreign tables.

## 3. Spec-Gen Design Implications

1. **Always inspect pushdown with `EXPLAIN VERBOSE`**: Foreign-table query specs should verify `WHERE`, `JOIN`, and `ORDER BY` pushdown explicitly; non-immutable expressions or unlisted extension functions silently degrade into full-table remote fetches.
2. **Tune `fetch_size`, `batch_size`, and `async_capable` for sharded topologies**: Default `fetch_size = 100`, `batch_size = 1`, and `async_capable = false` are conservative for single-row OLTP; analytical or partitioned FDW deployments require explicit overrides.
