# Research Supplement: PostgreSQL Subtransactions (`SAVEPOINT`), `pg_subtrans` SLRU Overflow & `MultiXact` Tuning

- **Batch**: `21513-b96` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H124`-`H126`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL subtransaction mechanics, SLRU cache overflow, hot-standby constraints, and PostgreSQL 17+ SLRU buffer parameters from [PostgreSQL 67.3: Subtransactions](https://www.postgresql.org/docs/current/subxacts.html), [PostgreSQL 19.4: Resource Consumption](https://www.postgresql.org/docs/current/runtime-config-resource.html), [PostgreSQL 26.4: Hot Standby](https://www.postgresql.org/docs/current/hot-standby.html), and the [PostgreSQL 17.0 Release Notes](https://www.postgresql.org/docs/release/17.0/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Subtransaction Creation & the 64-SubXID Per-Backend Cache

Subtransactions form a tree beneath a top-level transaction and are started either explicitly via `SAVEPOINT` (or PL/Python / PL/Tcl equivalents) or **implicitly** whenever a PL/pgSQL block enters an `EXCEPTION` clause:

- Every subtransaction that writes or locks rows is assigned a non-virtual transaction ID (`subxid`).
- PostgreSQL caches **up to 64 open subxids in shared memory per backend** (`PGPROC_MAX_CACHED_SUBXIDS = 64`).
- Once a single backend exceeds 64 open subxids, its subxid cache overflows: visibility checks across concurrent backends can no longer resolve subxids from the in-memory `PGPROC` array and must perform lookups in the `pg_subtrans` SLRU, sharply increasing storage I/O and contention.

### 2.2 Hot Standby Impact

Under [PostgreSQL 26.4: Hot Standby](https://www.postgresql.org/docs/current/hot-standby.html), long-lived write transactions on the primary that accumulate **more than 64 subtransactions** directly delay hot-standby readiness/snapshot establishment (the primary must close such long-lived overflowing write transactions before a standby can enable hot standby).

### 2.3 Configurable SLRU Buffers (`PostgreSQL 17+`)

PostgreSQL 17 introduced dedicated server-start GUCs (replacing fixed compile-time SLRU sizes) and renamed `pg_stat_slru` columns for clearer diagnostics:

- **`subtransaction_buffers`**: Shared memory (in `BLCKSZ`, typically 8 kB blocks) allocated to cache `pg_subtrans`. Default `0` auto-scales to `shared_buffers / 512`, clamped between `16` and `1024` blocks.
- **`multixact_member_buffers`** (default `32` blocks) and **`multixact_offset_buffers`**: Shared memory caching `pg_multixact/members` and offsets when multiple transactions (or subtransactions) concurrently lock the same row (e.g., `FOR KEY SHARE` / foreign-key checks). All three parameters require a server restart to change.

## 3. Architecture & Operational Guardrails

| Hazard                                                                 | Root Cause                                                                                                                                                    | Guardrail                                                                                                                                         |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Sudden throughput cliff under concurrent queries                       | A single transaction executes >64 `SAVEPOINT`s or PL/pgSQL `EXCEPTION` blocks (e.g., per-row upsert loop), overflowing the 64-subxid cache into `pg_subtrans` | Replace `EXCEPTION WHEN unique_violation` loops with `INSERT ... ON CONFLICT DO UPDATE/NOTHING` and avoid nested ORM savepoints inside bulk loops |
| Hot standby startup / snapshot stalls                                  | Long-running write transaction on primary holds >64 subtransactions open                                                                                      | Keep write transactions short and cap subtransaction depth well below 64 per transaction                                                          |
| SLRU thrashing on legacy workloads with unavoidable subxacts/row locks | Undersized `pg_subtrans` or `pg_multixact` SLRU caches                                                                                                        | Monitor `pg_stat_slru` evictions and tune `subtransaction_buffers` / `multixact_member_buffers` on PostgreSQL 17+                                 |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Documentation 67.3: Subtransactions -- PostgreSQL](https://www.postgresql.org/docs/current/subxacts.html)
- [Documentation 19.4: Resource Consumption -- PostgreSQL](https://www.postgresql.org/docs/current/runtime-config-resource.html)
- [Documentation 26.4: Hot Standby -- PostgreSQL](https://www.postgresql.org/docs/current/hot-standby.html)
- [PostgreSQL 17.0 Release Notes -- PostgreSQL](https://www.postgresql.org/docs/release/17.0/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Sudden throughput cliff under concurrent queries | A single transaction executes >64 `SAVEPOINT`s or PL/pgSQL `EXCEPTION` blocks (e.g., per-row upsert loop), overflowing the 64-subxid cache into `pg_subtrans` | Replace `EXCEPTION WHEN unique_violation` loops with `INSERT ... ON CONFLICT DO UPDATE/NOTHING` and avoid nested ORM savepoints inside bulk loops |
  | Hot standby startup / snapshot stalls | Long-running write transaction on primary holds >64 subtransactions open | Keep write transactions short and cap subtransaction depth well below 64 per transaction |
  | SLRU thrashing on legacy workloads with unavoidable subxacts/row locks | Undersized `pg_subtrans` or `pg_multixact` SLRU caches | Monitor `pg_stat_slru` evictions and tune `subtransaction_buffers` / `multixact_member_buffers` on PostgreSQL 17+ |
