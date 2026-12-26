# Research Supplement: PostgreSQL Materialized Views & `REFRESH MATERIALIZED VIEW CONCURRENTLY`

- **Batch**: `21513-b123` (`code-producer-seat`)
- **Track / Cells**: Track H (`H160`-`H162`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes materialized view refresh locking, unique-index prerequisites, and operational trade-offs from [PostgreSQL Documentation: REFRESH MATERIALIZED VIEW](https://www.postgresql.org/docs/current/sql-refreshmaterializedview.html) and [PostgreSQL Documentation: Explicit Locking](https://www.postgresql.org/docs/current/explicit-locking.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Standard Refresh vs `CONCURRENTLY` Lock Modes

- **Full Replacement (`ACCESS EXCLUSIVE`)**: `REFRESH MATERIALIZED VIEW name` (without `CONCURRENTLY`) re-executes the backing query, discards old contents, and replaces the relation under an `ACCESS EXCLUSIVE` lock, blocking all concurrent `SELECT` queries until the refresh finishes. When most rows change, non-concurrent refresh typically uses fewer resources and finishes faster.
- **Concurrent Refresh (`EXCLUSIVE`)**: `REFRESH MATERIALIZED VIEW CONCURRENTLY name` acquires an `EXCLUSIVE` lock, which conflicts with all write/DDL lock modes (and prevents a second concurrent refresh on the same view) but **allows concurrent `ACCESS SHARE` locks** so readers continue querying the prior snapshot while PostgreSQL computes a diff and applies row-level updates. For views where only a small fraction of rows change, `CONCURRENTLY` can also complete faster than a full rewrite.

### 2.2 Mandatory Index Prerequisites & Operational Rules

- **Unique Index Requirement**: `CONCURRENTLY` is permitted **only** if the materialized view has at least one `UNIQUE` index that:
  1. Uses **only column names** (not an expression index), and
  2. Covers **all rows** (must not be a partial index with a `WHERE` clause).
- **Population & `WITH [NO] DATA` Constraints**: `CONCURRENTLY` can only run when the materialized view is already populated (scannable); `CONCURRENTLY` and `WITH NO DATA` cannot be combined. Running `WITH NO DATA` leaves the view unscannable until a non-concurrent `WITH DATA` refresh populates it.
- **Ordering, Privileges & `search_path`**: Executing `REFRESH MATERIALIZED VIEW` requires the `MAINTAIN` privilege on the materialized view. Refresh does **not** guarantee preserving an `ORDER BY` from the defining query, and PostgreSQL temporarily restricts `search_path` to `pg_catalog, pg_temp` during refresh to prevent search-path hijacking.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                   | Guardrail                                                                                                               |
| ------------------------------------------------------ | ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| Read outages during scheduled analytics refreshes      | Running `REFRESH MATERIALIZED VIEW` without `CONCURRENTLY` on hot read views | Create a full-row, column-only `UNIQUE` index on the materialized view and refresh with `CONCURRENTLY`                  |
| Overlapping cron jobs queuing behind `EXCLUSIVE` locks | Firing refresh jobs faster than the backing query completes                  | Serialize refreshes per view (only one `REFRESH` can run at a time) and monitor refresh duration vs cadence             |
| `REFRESH` failures on unqualified function/table calls | Relying on session `search_path` inside the view's backing query             | Schema-qualify objects inside materialized view definitions because refresh sets `search_path` to `pg_catalog, pg_temp` |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [REFRESH MATERIALIZED VIEW -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/sql-refreshmaterializedview.html)
- [13.3. Explicit Locking -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/explicit-locking.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Read outages during scheduled analytics refreshes | Running `REFRESH MATERIALIZED VIEW` without `CONCURRENTLY` on hot read views | Create a full-row, column-only `UNIQUE` index on the materialized view and refresh with `CONCURRENTLY` |
  | Overlapping cron jobs queuing behind `EXCLUSIVE` locks | Firing refresh jobs faster than the backing query completes | Serialize refreshes per view (only one `REFRESH` can run at a time) and monitor refresh duration vs cadence |
  | `REFRESH` failures on unqualified function/table calls | Relying on session `search_path` inside the view's backing query | Schema-qualify objects inside materialized view definitions because refresh sets `search_path` to `pg_catalog, pg_temp` |
