# Research Supplement: PostgreSQL Prepared Statements & `plan_cache_mode` (Generic vs. Custom Plans)

- **Batch**: `21513-b101` (`code-producer-seat`)
- **Track / Cells**: Track H (`H130`-`H132`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL prepared statement planning semantics, the `plan_cache_mode` parameter, and automatic plan invalidation rules from [PostgreSQL Documentation: PREPARE](https://www.postgresql.org/docs/current/sql-prepare.html) and [PostgreSQL Documentation: 19.7 Query Planning](https://www.postgresql.org/docs/current/runtime-config-query.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Generic vs. Custom Plans & the Five-Execution Heuristic

A parameterized prepared statement (created via SQL `PREPARE`, extended query protocol, or PL/pgSQL) can run with either:

- **Custom plan**: Re-planned on each execution using the concrete bound parameter values, enabling skewed-distribution selectivity estimates, partial-index matching, and partition pruning.
- **Generic plan**: Parameter-independent plan cached and reused across executions, eliminating per-call planning overhead (always used for parameterless statements).

Under the default `plan_cache_mode = auto`:

1. PostgreSQL executes the **first five executions** using **custom plans** and computes their average estimated cost.
2. On the sixth execution, it builds a **generic plan** and compares its estimated cost against the average custom-plan cost.
3. Subsequent executions switch to the generic plan if its estimated cost is not so much higher than the average custom-plan cost that repeated replanning appears preferable.

### 2.2 `plan_cache_mode` Overrides & Inspection

- **`plan_cache_mode`** (`auto`, `force_generic_plan`, `force_custom_plan`; user-settable without restart): Evaluated at **execution time**, not at `PREPARE` time. Use `force_custom_plan` when skewed parameters cause an inaccurate generic cost estimate to win despite poor runtime latency; use `force_generic_plan` when planning overhead dominates simple high-QPS lookups.
- **Inspecting Active Plan Choice**: Run `EXPLAIN EXECUTE name(params);`. A **generic plan** displays parameter symbols (`$1`, `$2`), whereas a **custom plan** shows the substituted literal values. Active session statements are listed in `pg_prepared_statements`.

### 2.3 Automatic Re-Analysis & `search_path` Caveat

PostgreSQL automatically forces re-analysis and re-planning whenever referenced database objects undergo DDL changes, their planner statistics (`ANALYZE`) change, or `search_path` changes between calls. However, if a statement references an unqualified table name and a **new** table with that name is created in an earlier schema on `search_path`, no automatic re-parse occurs because the originally referenced object did not change.

## 3. Architecture & Operational Guardrails

| Hazard                                                        | Root Cause                                                                                                   | Guardrail                                                                                                                                 |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------- |
| Sudden latency cliff on the 6th execution of a prepared query | `plan_cache_mode = auto` switches to a generic plan that misses skewed MCVs or partial indexes               | Verify with `EXPLAIN EXECUTE` (check for `$1` vs literals); set `plan_cache_mode = force_custom_plan` for skewed-tenant queries           |
| Silent resolution to wrong schema table after DDL             | Unqualified table name in cached prepared statement when a shadowing table is added earlier in `search_path` | Schema-qualify table names in prepared statements and PL/pgSQL functions                                                                  |
| Session-scoped `PREPARE` collisions across pooled clients     | Prepared statements live per backend session (`pg_prepared_statements`)                                      | Ensure transaction-mode poolers either disable client named prepared statements or support protocol-level prepared statement multiplexing |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [PostgreSQL Documentation: PREPARE](https://www.postgresql.org/docs/current/sql-prepare.html)
- [PostgreSQL Documentation: 19.7 Query Planning (`plan_cache_mode`)](https://www.postgresql.org/docs/current/runtime-config-query.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Sudden latency cliff on the 6th execution of a prepared query | `plan_cache_mode = auto` switches to a generic plan that misses skewed MCVs or partial indexes | Verify with `EXPLAIN EXECUTE` (check for `$1` vs literals); set `plan_cache_mode = force_custom_plan` for skewed-tenant queries |
  | Silent resolution to wrong schema table after DDL | Unqualified table name in cached prepared statement when a shadowing table is added earlier in `search_path` | Schema-qualify table names in prepared statements and PL/pgSQL functions |
  | Session-scoped `PREPARE` collisions across pooled clients | Prepared statements live per backend session (`pg_prepared_statements`) | Ensure transaction-mode poolers either disable client named prepared statements or support protocol-level prepared statement multiplexing |
