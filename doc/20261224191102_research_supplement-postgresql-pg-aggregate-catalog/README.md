# Research Supplement: PostgreSQL pg_aggregate System Catalog

- **Batch**: `21513-b644` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H850-H852`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - PostgreSQL 19 Documentation, Section 52.2 `pg_aggregate`: https://www.postgresql.org/docs/current/catalog-pg-aggregate.html
  - PostgreSQL 19 Documentation, Section 52.1 System Catalogs Overview: https://www.postgresql.org/docs/current/catalogs-overview.html
  - PostgreSQL 19 Documentation, Section 9.22 Aggregate Functions: https://www.postgresql.org/docs/current/functions-aggregate.html

## Overview

The `pg_aggregate` system catalog stores metadata specific to aggregate functions (such as `sum`, `count`, `max`, `array_agg`, and user-defined aggregates registered via `CREATE AGGREGATE`). Every row in `pg_aggregate` extends a corresponding function entry in `pg_proc` joined on `aggfnoid = pg_proc.oid`, where `pg_proc` holds the aggregate's name, argument types, and return type.

## Key Columns & Execution Semantics

- **Identity & classification**:
  - `aggfnoid` (`regproc`, references `pg_proc.oid`): Primary key linking to the base function definition.
  - `aggkind` (`char`): Classifies the aggregate as `'n'` (normal), `'o'` (ordered-set, e.g., `percentile_cont`), or `'h'` (hypothetical-set, e.g., `rank`).
- **State transition & parallel partial aggregation**:
  - `aggtransfn` (`regproc`): Transition function updating the running state per input row.
  - `aggtranstype` (`oid`, references `pg_type.oid`): Internal transition state data type; `agginitval` (`text`) holds the external string representation of the initial state (or `NULL`).
  - `aggtransspace` (`int4`): Planner estimate of transition state size in bytes (`0` = default estimate; negative value signals unbounded growth such as `array_agg` or `string_agg`).
  - `aggfinalmodify` (`char`): Indicates whether `aggfinalfn` is read-only (`'r'`), shareable-incompatible (`'s'`), or mutates the transition state (`'w'`).
- **Moving-aggregate mode (window functions)**:
  - `aggmtransfn`, `aggminvtransfn`, `aggmfinalfn`, `aggmtranstype`, `aggmtransspace`, `aggminitval`, and `aggmfinalmodify` enable O(1) incremental window-frame updates when rows leave the frame.
- **Sort optimization**:
  - `aggsortop` (`oid`, references `pg_operator.oid`): Optional sort operator enabling index-based `MIN`/`MAX` planning.

## Applicability to `developing-today/code`

Schema introspection, query-planner diagnostics, and SQL-compatibility layers in `developing-today/code` can inspect `pg_aggregate` alongside `pg_proc` to distinguish normal vs. ordered-set aggregates, detect moving-aggregate support, and flag unbounded-state aggregates (`aggtransspace < 0`) during memory budgeting.
