# Research Supplement: PostgreSQL Generated Columns -- `VIRTUAL` vs `STORED` & Immutability Rules

- **Batch**: `21513-b112` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H145`-`H147`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `VIRTUAL` and `STORED` generated columns, expression restrictions, and semantic distinctions from column `DEFAULT` expressions in [PostgreSQL Documentation: Section 5.4, Generated Columns](https://www.postgresql.org/docs/current/ddl-generated-columns.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `VIRTUAL` vs `STORED` Generated Columns

A generated column (`GENERATED ALWAYS AS (expr)`) is always computed from other columns in the same row:

- **`VIRTUAL` (Default in Current PostgreSQL)**: Occupies no disk storage and is computed dynamically when read (analogous to a view at the column level).
- **`STORED`**: Computed on `INSERT` and `UPDATE` and persisted on disk like a regular column (analogous to an automatically maintained materialized view at the column level). Note that older PostgreSQL releases (e.g., PostgreSQL 16) supported only `STORED` and required the explicit `STORED` keyword.

### 2.2 Write Semantics & Comparison to Column `DEFAULT`

- **No Direct Writes**: Callers cannot supply an explicit value for a generated column in `INSERT` or `UPDATE` statements (only the keyword `DEFAULT` is accepted).
- **Generated Column vs `DEFAULT`**:
  - A `DEFAULT` is evaluated **once** on `INSERT` if omitted, can be overridden by the caller, may use volatile functions (such as `random()` or `now()`), and cannot reference other columns of the table.
  - A generated column is recomputed whenever the row changes, cannot be overridden, references other columns in the current row, and forbids volatile functions.

### 2.3 Expression Restrictions

- Generation expressions may call **only `IMMUTABLE` functions**.
- Generation expressions **cannot** use subqueries, reference other rows/tables, reference another generated column, or reference system columns.

## 3. Architecture & Operational Guardrails

| Hazard                                                      | Root Cause                                                                                                                   | Guardrail                                                                                                                   |
| ----------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Migration failure on older PostgreSQL versions              | Omitting `STORED` on PostgreSQL <= 17 where `VIRTUAL` is unsupported                                                         | Specify `VIRTUAL` or `STORED` explicitly and align syntax with the cluster's minimum supported PostgreSQL version           |
| `ERROR: generation expression is not immutable`             | Calling `STABLE`/`VOLATILE` functions (e.g., timezone-dependent `timestamptz` casts or `now()`) inside `GENERATED ALWAYS AS` | Restrict generation expressions to strictly `IMMUTABLE` pure transformations (e.g., explicit UTC conversions or arithmetic) |
| Application `INSERT` breaks after adding a generated column | ORM or bulk writer supplies explicit values for all table columns                                                            | Exclude generated columns from write projections or pass `DEFAULT`                                                          |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Section 5.4. Generated Columns -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/ddl-generated-columns.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Migration failure on older PostgreSQL versions | Omitting `STORED` on PostgreSQL <= 17 where `VIRTUAL` is unsupported | Specify `VIRTUAL` or `STORED` explicitly and align syntax with the cluster's minimum supported PostgreSQL version |
  | `ERROR: generation expression is not immutable` | Calling `STABLE`/`VOLATILE` functions (e.g., timezone-dependent `timestamptz` casts or `now()`) inside `GENERATED ALWAYS AS` | Restrict generation expressions to strictly `IMMUTABLE` pure transformations (e.g., explicit UTC conversions or arithmetic) |
  | Application `INSERT` breaks after adding a generated column | ORM or bulk writer supplies explicit values for all table columns | Exclude generated columns from write projections or pass `DEFAULT` |
