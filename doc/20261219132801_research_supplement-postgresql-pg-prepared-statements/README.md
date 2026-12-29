# Research Supplement: PostgreSQL `pg_prepared_statements` System View

- **Batch**: `21513-b396` (Track H, cells `H523-H525`)
- **Primary Sources**:
  - PostgreSQL Documentation -- `pg_prepared_statements` (Section 53.17): <https://www.postgresql.org/docs/current/view-pg-prepared-statements.html>
  - PostgreSQL Documentation -- `PREPARE`: <https://www.postgresql.org/docs/current/sql-prepare.html>

## 1. Session-Scoped Lifecycle

`pg_prepared_statements` is a read-only system view that lists every prepared statement currently available in the active session (one row per prepared statement). Rows appear when a statement is created via SQL `PREPARE` or the frontend/backend extended query protocol and disappear when released (for example, via `DEALLOCATE`).

## 2. Columns and Plan-Choice Observability

- **`name` (`text`)**: Session-unique identifier of the prepared statement.
- **`statement` (`text`)**: Query string submitted by the client -- the full `PREPARE` command when created via SQL, or the underlying query text when created via the frontend/backend protocol.
- **`prepare_time` (`timestamptz`)**: Timestamp at which the prepared statement was created.
- **`parameter_types` (`regtype[]`)** & **`result_types` (`regtype[]`)**: Arrays of expected parameter types and returned column types (elements can be cast from `regtype` to `oid`); `result_types` is `NULL` for statements that return no rows (such as DML without `RETURNING`).
- **`from_sql` (`bool`)**: `true` if created via SQL `PREPARE`, `false` if created through the frontend/backend protocol.
- **`generic_plans` (`int8`)** & **`custom_plans` (`int8`)**: Counters tracking how many times PostgreSQL chose a generic plan versus a custom parameter-bound plan, enabling direct diagnosis of `plan_cache_mode` behavior.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the PostgreSQL documentation URLs resolve.
