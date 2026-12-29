# Research Supplement: PostgreSQL Visibility Map (`VM`), Index-Only Scans & `VACUUM` Eager Freezing

- **Batch**: `21513-b99` (`code-producer-seat`)
- **Track / Cells**: Track H (`H127`-`H129`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL Visibility Map (`VM`) internals, Index-Only Scan (`IOS`) heap-fetch fallbacks, and eager page freezing from [PostgreSQL 24.1: Routine Vacuuming](https://www.postgresql.org/docs/current/routine-vacuuming.html), [PostgreSQL Index-Only Scans & Visibility Map Internals](https://dev.to/software_mvp-factory/postgresql-index-only-scans-and-visibility-map-internals-the-vacuum-dependency-thats-killing-your-37f0), and [How Index-Only Scans Work in PostgreSQL](https://www.vincentschmalbach.com/how-index-only-scans-work-in-postgresql/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Two Bits per Heap Page: `all-visible` & `all-frozen`

PostgreSQL maintains a compact **Visibility Map (VM)** -- orders of magnitude smaller than the heap, so it stays resident in shared buffers -- storing **two bits per heap page**:

- **`all-visible`**: Every tuple on the heap page is visible to all current and future transactions. During an **Index-Only Scan**, PostgreSQL consults the VM first; if `all-visible` is set, it trusts the covering index entry and **skips the heap page fetch**.
- **`all-frozen`**: Every tuple on the heap page is frozen and safe for `VACUUM` (including anti-wraparound aggressive vacuums) to skip.

### 2.2 Write Churn, `heap_fetches` Fallback & Eager Freezing

- **Writes Clear VM Bits; Only `VACUUM` Sets Them**: Any `INSERT`, `UPDATE`, or `DELETE` touching a heap page clears its `all-visible` (and `all-frozen`) VM bits. Seeing `Index Only Scan` in `EXPLAIN` only confirms the planner chose that strategy -- if the VM bit is unset, execution silently falls back to reading the heap page to verify MVCC visibility.
- **Measuring Real IOS Effectiveness**: Track `Heap Fetches` in `EXPLAIN (ANALYZE, BUFFERS)` (and `heap_fetches` in index statistics) rather than assuming `Index Only Scan` implies zero heap I/O.
- **Eager Freezing in Normal `VACUUM`**: When a table accumulates a backlog of `all-visible` but not `all-frozen` pages, modern PostgreSQL normal `VACUUM` can eagerly scan a bounded share of skippable pages to freeze them early, reducing the work required by future aggressive anti-wraparound vacuums.

## 3. Architecture & Operational Guardrails

| Hazard                                          | Root Cause                                                                             | Guardrail                                                                                                                 |
| ----------------------------------------------- | -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `Index Only Scan` degrades into random heap I/O | High write rate clears `all-visible` bits faster than default autovacuum restores them | Lower per-table `autovacuum_vacuum_scale_factor` (e.g., `0.01`) and `autovacuum_vacuum_cost_delay` on IOS-critical tables |
| Post-ETL / bulk-load read latency spike         | Bulk writes clear VM bits en masse before read traffic hits                            | Run `VACUUM (ANALYZE) <table>` immediately after batch imports or migrations to restore VM coverage                       |
| False confidence from `EXPLAIN` plan shape      | `Index Only Scan` node appears even when `Heap Fetches` is near 100%                   | Audit `Heap Fetches` in `EXPLAIN (ANALYZE, BUFFERS)` and monitor `heap_fetch_rate` (`< 0.05` target for hot IOS tables)   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Documentation 24.1: Routine Vacuuming -- PostgreSQL](https://www.postgresql.org/docs/current/routine-vacuuming.html)
- [How Index-Only Scans Work in PostgreSQL -- Vincent Schmalbach](https://www.vincentschmalbach.com/how-index-only-scans-work-in-postgresql/)
- [PostgreSQL Index-Only Scans and Visibility Map Internals -- DEV Community](https://dev.to/software_mvp-factory/postgresql-index-only-scans-and-visibility-map-internals-the-vacuum-dependency-thats-killing-your-37f0)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Post-ETL / bulk-load read latency spike | Bulk writes clear VM bits en masse before read traffic hits | Run `VACUUM (ANALYZE) <table>` immediately after batch imports or migrations to restore VM coverage |
  | False confidence from `EXPLAIN` plan shape | `Index Only Scan` node appears even when `Heap Fetches` is near 100% | Audit `Heap Fetches` in `EXPLAIN (ANALYZE, BUFFERS)` and monitor `heap_fetch_rate` (`< 0.05` target for hot IOS tables) |
