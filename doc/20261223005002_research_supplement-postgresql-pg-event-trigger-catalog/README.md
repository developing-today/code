# Research Supplement: PostgreSQL System Catalog -- `pg_event_trigger`

- **Batch**: `21513-b560` (Track H, items `H742-H744`)
- **Primary Reference**:
  - [PostgreSQL Documentation: 52.21. pg_event_trigger](https://www.postgresql.org/docs/current/catalog-pg-event-trigger.html)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

In PostgreSQL (Documentation Section 52.21, cross-referenced to Chapter 38 on Event Triggers), the `pg_event_trigger` system catalog stores database-wide event triggers. Unlike ordinary table triggers (`pg_trigger`) that fire on DML operations for a single relation, event triggers fire on global DDL or database-level events across the database.

## 2. Schema and Column Semantics

`pg_event_trigger` defines seven columns:

- `oid` (`oid`): Unique row identifier for the event trigger entry.
- `evtname` (`name`): Event trigger name, which must be unique within the database.
- `evtevent` (`name`): Identifies the event for which this trigger fires (for example, `ddl_command_start`, `ddl_command_end`, `sql_drop`, or `table_rewrite`).
- `evtowner` (`oid`, references `pg_authid.oid`): Role OID of the event trigger owner.
- `evtfoid` (`oid`, references `pg_proc.oid`): Function OID invoked when the event trigger fires.
- `evtenabled` (`char`): Controls in which `session_replication_role` modes the event trigger fires:
  - `O`: Fires in `origin` and `local` modes.
  - `D`: Trigger is disabled.
  - `R`: Fires in `replica` mode.
  - `A`: Fires always regardless of replication role.
- `evttags` (`text[]`): Array of SQL command tags restricting when the trigger fires; `NULL` means firing is not restricted by command tag.

## 3. Operational Considerations

Because event triggers execute automatically on DDL events, inspecting `pg_event_trigger` is essential when auditing schema migration safety, logical replication behavior, and database governance:

1. **Replication Interaction**: Checking `evtenabled` reveals whether a DDL audit or guardrail trigger will fire during logical replay (`R` or `A`) or only on primary/local sessions (`O`).
2. **Scoped Filtering**: Narrowing `evttags` to specific command tags avoids unnecessary function invocation overhead on unrelated DDL statements.
3. **Ownership and Privilege Audits**: Joining `evtowner` against `pg_authid` and `evtfoid` against `pg_proc` identifies privileged trigger functions that run automatically during migrations.

## 4. Relevance to developing-today/code

For PostgreSQL schema introspection, migration tooling, and database safety checks in `developing-today/code`:

1. Schema-diff and migration runners should query `pg_event_trigger` before applying DDL batches to detect active `O`/`A` triggers that could block or rewrite statements.
2. Recording `evtenabled` and `evttags` in catalog snapshots ensures parity between primary and replica environments.
