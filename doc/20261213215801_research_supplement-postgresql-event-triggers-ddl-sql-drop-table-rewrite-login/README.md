# Research Supplement: PostgreSQL -- Event Triggers (`ddl_command_start`, `ddl_command_end`, `sql_drop`, `table_rewrite`, `login`)

- **Batch**: `21513-b128` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H166`-`H168`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL's database-global event trigger architecture, supported DDL and login events, catalog-inspection helper functions, and operational failure modes from [PostgreSQL Documentation: Chapter 38 -- Event Triggers](https://www.postgresql.org/docs/current/event-triggers.html), [Section 38.1 -- Overview of Event Trigger Behavior](https://www.postgresql.org/docs/current/event-trigger-definition.html), and [Section 9.31 -- Event Trigger Functions](https://www.postgresql.org/docs/current/functions-event-triggers.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Supported Events & Firing Order

- **Database-Global Scope**: Unlike regular table-attached DML triggers, event triggers are global to a single database and must be written in a procedural language with event-trigger support (e.g., PL/pgSQL) or C (not plain SQL).
- **Five Supported Events**:
  - `ddl_command_start`: Fires just before execution of DDL commands (`CREATE`, `ALTER`, `DROP`, `COMMENT`, `GRANT`, `IMPORT FOREIGN SCHEMA`, `REINDEX`, `REFRESH MATERIALIZED VIEW`, `REVOKE`, `SECURITY LABEL`, plus `SELECT INTO`), before existence checks on the target object. It **never** fires for shared-object DDL (databases, roles, tablespaces, parameter privileges, `ALTER SYSTEM`) or commands targeting event triggers themselves.
  - `table_rewrite`: Fires just before `ALTER TABLE` or `ALTER TYPE` rewrites a table's physical heap.
  - `sql_drop`: Fires just before `ddl_command_end` for any command that drops database objects, **after** the objects have already been removed from the system catalogs.
  - `ddl_command_end`: Fires after DDL actions complete (while still inside the uncommitted transaction, so system catalogs reflect the new state).
  - `login`: Fires whenever an authenticated user connects to the database -- including on **standby servers**.

### 2.2 Introspection Functions & `login` Lockout Recovery

- **DDL & Drop Inspection**: `pg_event_trigger_ddl_commands()` (valid only inside `ddl_command_end`) returns one row per base command (`classid`, `objid`, `objsubid`, `command_tag`, `object_type`, `schema_name`, `object_identity`, `in_extension`, `command`). `pg_event_trigger_dropped_objects()` (valid only inside `sql_drop`) lists all dropped objects (including cascade targets, distinguishing `original` root drops) because those rows are already gone from `pg_class`/`pg_proc`.
- **`login` Trigger Hazards**: A buggy `login` trigger -- or one that attempts database writes when firing on a read-only standby -- can lock all users out of the database. Recovery uses `event_triggers = false` in the connection string or configuration file, or starting PostgreSQL in single-user mode (where event triggers are disabled). Canceling a connection in `psql` does not abort an in-progress `login` trigger.

## 3. Architecture & Operational Guardrails

| Hazard                                             | Root Cause                                                                                             | Guardrail                                                                                                                          |
| -------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------- |
| Total database login lockout on primary or standby | Buggy `login` event trigger or write attempt inside a `login` trigger executing on a read-only standby | Guard writes with `NOT pg_is_in_recovery()`, keep `login` triggers fast, and verify `event_triggers = false` break-glass procedure |
| Missing catalog rows inside `sql_drop` handlers    | Querying `pg_class` or `pg_namespace` directly after drop instead of reading trigger metadata          | Use `pg_event_trigger_dropped_objects()` exclusively to inspect dropped object identities                                          |
| Silent audit gaps on cluster-wide DDL              | Assuming `ddl_command_start`/`ddl_command_end` capture role, database, or tablespace changes           | Pair database event triggers with `log_statement = 'ddl'` or `pgaudit` for shared-object and `ALTER SYSTEM` auditing               |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Chapter 38: Event Triggers -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/event-triggers.html)
- [Section 38.1: Overview of Event Trigger Behavior -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/event-trigger-definition.html)
- [Section 9.31: Event Trigger Functions -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/functions-event-triggers.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Missing catalog rows inside `sql_drop` handlers | Querying `pg_class` or `pg_namespace` directly after drop instead of reading trigger metadata | Use `pg_event_trigger_dropped_objects()` exclusively to inspect dropped object identities |
  | Silent audit gaps on cluster-wide DDL | Assuming `ddl_command_start`/`ddl_command_end` capture role, database, or tablespace changes | Pair database event triggers with `log_statement = 'ddl'` or `pgaudit` for shared-object and `ALTER SYSTEM` auditing |
