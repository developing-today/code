# Research Supplement: PostgreSQL -- `pg_stat_user_functions`

- **Batch / Track / Cells**: `21513-b465` / Track H (PostgreSQL System Catalogs & Statistics Views) / `H616-H618`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, Chapter 27.2 "The Cumulative Statistics System" (`pg_stat_user_functions` and companion `pg_stat_xact_user_functions`, introduced in PostgreSQL 8.4).
  - Official documentation: <https://www.postgresql.org/docs/current/monitoring-stats.html>
  - Catalog encyclopedia: <https://pgpedia.info/p/pg_stat_user_functions.html>
  - Operational reference: <https://www.postgresscripts.com/post/track-function-execution-stats-with-pg-stat-user-functions/>

## 1. View Purpose and Schema

`pg_stat_user_functions` reports cumulative per-function execution counts and elapsed timings for tracked user-defined functions in the current database. Unlike `pg_stat_statements` (which aggregates per top-level SQL statement), `pg_stat_user_functions` attributes execution time across nested function call chains.

| Column       | Type               | Meaning                                                                                           |
| ------------ | ------------------ | ------------------------------------------------------------------------------------------------- |
| `funcid`     | `oid`              | OID of the function (joins to `pg_proc.oid`; disambiguates overloaded functions sharing a name).  |
| `schemaname` | `name`             | Name of the schema containing the function.                                                       |
| `funcname`   | `name`             | Name of the function.                                                                             |
| `calls`      | `bigint`           | Number of times this function has been called.                                                    |
| `total_time` | `double precision` | Total time spent in this function and all other functions called by it (milliseconds).            |
| `self_time`  | `double precision` | Total time spent in this function itself, excluding nested tracked function calls (milliseconds). |

## 2. Controlling Collection with `track_functions`

By default, `pg_stat_user_functions` is empty because `track_functions` defaults to `none`. Superusers (or roles granted `SET` privilege on the parameter) can configure `track_functions` to:

- `none` (default): function call tracking disabled.
- `pl`: tracks procedural-language functions only (e.g., PL/pgSQL).
- `all`: tracks procedural-language, SQL, and C-language functions.

**Planner inlining caveat**: Even with `track_functions = all`, PostgreSQL does not track SQL-language functions that the query planner inlines directly into the calling query. Absence from `pg_stat_user_functions` therefore does not prove an inlinable SQL helper was never invoked.

## 3. Consistency, Flush Lag, and Transactional Companion View

- **Backend flush interval**: Backends flush cumulative counters to shared statistics at most once per `PGSTAT_MIN_INTERVAL` (default 1 second), so freshly completed calls may not appear immediately.
- **Snapshot caching (`stats_fetch_consistency`)**: Under the default `stats_fetch_consistency = cache`, repeated queries within the same transaction return cached counter snapshots; monitoring agents that poll within long-lived transactions should use `stats_fetch_consistency = none` (or separate transactions) to read fresh shared-memory counters.
- **`pg_stat_xact_user_functions`**: Shares the same column shape but reports only calls executed during the **current uncommitted transaction** (not yet folded into `pg_stat_user_functions`), making it ideal for isolating a single code path inside a test transaction.

## 4. Specification and Design Takeaways for Spec-Gen

- **Key by `funcid`, never `(schemaname, funcname)` alone**: PostgreSQL supports function overloading by argument signature; telemetry scrapers must key series on `funcid` (or join `pg_proc` for `pg_get_function_identity_arguments(funcid)`) to avoid colliding overloaded functions.
- **Distinguish inclusive vs. exclusive latency**: Alerting and flamegraph-style attribution should compare `self_time` (hotspots inside the function body) against `total_time` (entry-point wrappers delegating to callees).

## 5. Verification Checklist (Integrator / Reviewer)

- Verify all primary-source URLs resolve cleanly.
- Confirm columns (`funcid`, `schemaname`, `funcname`, `calls`, `total_time`, `self_time`), `track_functions` modes (`none`/`pl`/`all`), SQL inlining caveat, and `pg_stat_xact_user_functions` against PostgreSQL documentation.
- Confirm additive-only scope under `doc/20261220234504_research_supplement-postgresql-pg-stat-user-functions/README.md`.
