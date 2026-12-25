# Research Supplement: PostgreSQL `DEFERRABLE` Constraints, `SET CONSTRAINTS` & `ON CONFLICT` Limits

- **Batch**: `21513-b157` (`code-producer-seat`)
- **Track / Cells**: Track H (`H205`-`H207`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL's documentation for [`SET CONSTRAINTS`](https://www.postgresql.org/docs/current/sql-set-constraints.html), [`CREATE TABLE`](https://www.postgresql.org/docs/current/sql-createtable.html), and [`CREATE TRIGGER`](https://www.postgresql.org/docs/current/sql-createtrigger.html), detailing which constraints support deferral, transaction-scoped check timing, the `ON CONFLICT` arbiter exclusion, and constraint-trigger `WHEN` evaluation rules.

## 2. Deferrable Constraint Kinds and Timing Modes (`H205`)

- **Supported kinds**: In PostgreSQL, only `UNIQUE`, `PRIMARY KEY`, `EXCLUDE`, and `REFERENCES` (foreign key) constraints -- plus `AFTER ... FOR EACH ROW` constraint triggers -- can be declared `DEFERRABLE`. `NOT NULL` and `CHECK` constraints are **never** deferrable.
- **Default is `NOT DEFERRABLE`**: Non-deferrable constraints (including `UNIQUE` and `EXCLUDE`) are checked immediately during command execution -- not at end-of-statement as the SQL standard allows.
- **`INITIALLY IMMEDIATE` vs `INITIALLY DEFERRED`**: A `DEFERRABLE` constraint checks at end-of-statement when `INITIALLY IMMEDIATE` (default) or at transaction `COMMIT` when `INITIALLY DEFERRED`. Within a transaction block, `SET CONSTRAINTS { ALL | name [, ...] } { DEFERRED | IMMEDIATE }` switches timing for the current transaction (outside a transaction block, it emits a warning and has no effect).

## 3. Foreign-Key Referential Actions and `ON CONFLICT` Arbiter Exclusion (`H206`)

- **Cannot be `INSERT ... ON CONFLICT` arbiters**: PostgreSQL explicitly prohibits using a `DEFERRABLE` `UNIQUE` or `PRIMARY KEY` constraint as a conflict arbiter in `INSERT ... ON CONFLICT` (upsert) statements, even when the constraint is currently in `IMMEDIATE` mode.
- **Referential actions still run immediately**: On a deferred foreign key, `ON UPDATE`/`ON DELETE` referential actions (`CASCADE`, `SET NULL`, `RESTRICT`) still execute as part of the data-changing command; only `NO ACTION` errors are postponed to constraint check time.

## 4. Constraint Trigger `WHEN` Clause Nuance (`H207`)

- For `CREATE CONSTRAINT TRIGGER ... AFTER ... FOR EACH ROW DEFERRABLE`, `SET CONSTRAINTS` defers firing of the trigger function until `COMMIT`, **but** the trigger's `WHEN (...)` condition is evaluated **immediately** after the row modification -- if `WHEN` evaluates to false at statement time, the trigger is never queued for commit-time execution.

## 5. Actionable Engineering & Lint Takeaways

1. **Never mark a `UNIQUE` or `PRIMARY KEY` constraint `DEFERRABLE` if application code relies on `INSERT ... ON CONFLICT`**: Keep upsert-arbiter constraints `NOT DEFERRABLE` and restructure multi-row swaps if needed.
2. **Only issue `SET CONSTRAINTS` inside an explicit `BEGIN ... COMMIT` block**: Outside a transaction block it is a no-op with a warning.
3. **Do not put state-dependent final checks inside a deferred constraint trigger's `WHEN` clause**: Perform commit-time checks inside the trigger function body, since `WHEN` runs immediately at row-update time.

## 6. References

- [PostgreSQL Documentation: `SET CONSTRAINTS`](https://www.postgresql.org/docs/current/sql-set-constraints.html)
- [PostgreSQL Documentation: `CREATE TABLE` (`DEFERRABLE` / `INITIALLY DEFERRED`)](https://www.postgresql.org/docs/current/sql-createtable.html)
- [PostgreSQL Documentation: `CREATE TRIGGER` (Constraint Triggers)](https://www.postgresql.org/docs/current/sql-createtrigger.html)
