# Research Supplement: PostgreSQL -- `postgres_fdw` Query Planning, `use_remote_estimate`, `fetch_size` & `batch_size`

- **Batch**: `21513-b130` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H169`-`H171`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `postgres_fdw` cost estimation, local vs remote statistics management, and cursor/insert batching options from [PostgreSQL Documentation: F.40 `postgres_fdw`](https://www.postgresql.org/docs/current/postgres-fdw.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Local vs Remote Cost Estimation (`use_remote_estimate`)

- **Default Local Planning (`use_remote_estimate = false`)**: By default, `postgres_fdw` estimates row counts and costs locally and adds `fdw_startup_cost` and `fdw_tuple_cost` to account for remote round-trip overhead.
- **Necessity of `ANALYZE` on Foreign Tables**: When `use_remote_estimate` is `false`, local estimates are inaccurate unless local copies of the remote table's statistics exist. Running `ANALYZE` on a foreign table scans the remote table and stores local `pg_statistic` entries (remembering that `autovacuum` does **not** automatically analyze foreign tables).
- **Remote `EXPLAIN` Trade-Off (`use_remote_estimate = true`)**: Enabling `use_remote_estimate` issues remote `EXPLAIN` commands during local planning to obtain accurate remote costs, improving join/pushdown decisions at the expense of extra planning-time network round trips.

### 2.2 Cursor `fetch_size` & Bulk Insert `batch_size`

- **Per-Fetch Row Batching (`fetch_size`)**: `fetch_size` controls how many rows `postgres_fdw` retrieves per cursor `FETCH` round trip (default `100`). It can be set on either the foreign server or an individual foreign table, with the table-level option overriding the server-level default.
- **Bulk Insert Batching (`batch_size`)**: `batch_size` specifies how many rows `postgres_fdw` packs into each remote `INSERT` operation (applicable to `INSERT` and `COPY FROM` targeting foreign tables), reducing network round-trip latency on bulk writes.

## 3. Architecture & Operational Guardrails

| Hazard                                          | Root Cause                                                                                               | Guardrail                                                                                                          |
| ----------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| Catastrophic join plans over foreign tables     | `use_remote_estimate = false` combined with missing local statistics (`autovacuum` skips foreign tables) | Schedule periodic `ANALYZE` on foreign tables or enable `use_remote_estimate = true` on low-QPS analytical servers |
| High latency scanning large foreign result sets | Leaving `fetch_size` at its default `100` rows over high-RTT WAN/cross-AZ links                          | Raise `fetch_size` (e.g., `1000`-`10000`) on analytical foreign tables while bounding memory per cursor            |
| Slow bulk `INSERT` / `COPY` into foreign tables | Default single-row remote inserts (`batch_size = 1`) incurring one RTT per tuple                         | Configure `batch_size` on the foreign server or target table when bulk-loading remote partitions                   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [F.40 `postgres_fdw` -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/postgres-fdw.html)
