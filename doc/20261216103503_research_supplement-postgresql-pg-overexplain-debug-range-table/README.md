# Research Supplement: PostgreSQL 18 `contrib/pg_overexplain`

- **Batch**: `21513-b247` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H325`-`H327`)
- **Refs**: `#21513`, `#18437`, `#20785`

## Overview

Introduced in PostgreSQL 18 as a `contrib` module built on core `EXPLAIN` extensibility hooks (`GetExplainExtensionId`, `RegisterExtensionExplainOption`, `explain_per_node_hook`, and `explain_per_plan_hook`), `pg_overexplain` adds two diagnostic `EXPLAIN` options -- `DEBUG` and `RANGE_TABLE` -- without requiring `CREATE EXTENSION`.

Sessions activate it on demand via `LOAD 'pg_overexplain';` or preload it via `session_preload_libraries` / `shared_preload_libraries` in `postgresql.conf`. It bridges the gap between standard `EXPLAIN` and the voluminous server logs emitted by `debug_print_plan`.

## `EXPLAIN (DEBUG)` Output

Displays low-level `Plan` and `PlannedStmt` fields normally omitted from standard `EXPLAIN`:

- **Per-Node (`Plan`) Fields**:
  - `Disabled Nodes`: Raw `plan->disabled_nodes` counter (whereas standard `EXPLAIN` derives `Disabled: true` by comparing a node's count against the sum of its children).
  - `Parallel Safe`: Raw `plan->parallel_safe` boolean indicating whether the node is eligible beneath a `Gather` / `Gather Merge` node, even if not currently placed under one.
  - `Plan Node ID`: Unique internal node identifier used to coordinate parallel worker activity.
  - `extParam` and `allParam`: Numbered executor parameter dependency sets (omitted in text mode when empty).
- **Per-Query (`PlannedStmt`) Fields**:
  - `Command Type` (e.g., `select`, `update`), `Flags` (`hasReturning`, `hasModifyingCTE`, `canSetTag`, `transientPlan`, `dependsOnRole`, `parallelModeNeeded`), `Subplans Needing Rewind`, `Relation OIDs`, `Executor Parameter Types` (internal nested-loop/correlated parameter OIDs, distinct from user prepared-statement parameters), and `Parse Location`.

## `EXPLAIN (RANGE_TABLE)` Output

Exposes the query's Range Table (`RangeTblEntry` list indexed by Range Table Index / RTI) from the plan tree:

- Shows base relations, join combinations, subqueries, CTE entries (`CTE Name` for `cte` RTEs), and grouping/aggregation levels alongside per-node RTI references and `Eref` metadata.
- Helps diagnose view expansion, rewrite rules, unexpected CTE materialization, and planner hook behavior.

## Stability Caveat

Because `pg_overexplain` directly reflects internal `Plan`, `PlannedStmt`, and `RangeTblEntry` C structs, its output format is explicitly subject to change across PostgreSQL releases and is intended for planner debugging rather than stable application parsing.

## Primary Sources

- [PostgreSQL Documentation -- `pg_overexplain`](https://www.postgresql.org/docs/current/pgoverexplain.html)
- [PostgreSQL Source -- `pg_overexplain.c`](https://doxygen.postgresql.org/pg__overexplain_8c_source.html)
- [PostgreSQL Documentation -- Parallel Safety](https://www.postgresql.org/docs/current/parallel-safety.html)
