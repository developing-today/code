# Research Supplement: PostgreSQL `dblink` Contrib Module

- **Batch**: `21513-b351` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H463`-`H465`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _F.12. dblink_ -- https://www.postgresql.org/docs/current/dblink.html

## 1. Connection Lifecycle and Query Execution Surface (H463)

The `dblink` contrib extension enables a PostgreSQL backend session to open libpq client connections to other PostgreSQL databases (or back to the same cluster) and execute ad-hoc SQL queries or DML statements directly from SQL:

1. **Named vs. Unnamed Connections**:
   - `dblink_connect([connname text,] connstr text)` opens a persistent named connection (or a single unnamed session connection) scoped to the local backend until `dblink_disconnect([connname])` or session exit.
   - `dblink_get_connections()` returns a `text[]` array of all currently open named connections in the local session.
   - `connstr` may be either a standard libpq key-value connection string / URI OR the name of an existing `FOREIGN SERVER` (using the `dblink_fdw` foreign-data wrapper and its `USER MAPPING` for credentials).
2. **Synchronous Queries and DML**:
   - `dblink([connname_or_connstr,] sql [, fail_on_error])` executes a remote query and returns `SETOF record`; callers MUST supply a column definition list (`AS t(id int, name text)`) unless wrapped in a typed SQL view or function.
   - `dblink_exec([connname_or_connstr,] sql [, fail_on_error])` executes non-row-returning SQL (`INSERT`, `UPDATE`, `DELETE`, DDL) and returns the command status tag (`text`).
   - Because each `dblink` call runs in an independent remote session, remote commits are **autonomous** (not rolled back if the local transaction aborts -- commonly used for audit logging, though lacking 2PC atomicity unless paired with `PREPARE TRANSACTION`).

## 2. Asynchronous Queries and Cursor Streaming (H464)

- **Non-Blocking / Asynchronous Pipeline**:
  - `dblink_send_query(connname, sql)` dispatches a query asynchronously and returns `1` on success.
  - `dblink_is_busy(connname)` returns `1` while the remote query is still executing and `0` once ready; `dblink_get_result(connname [, fail_on_error])` drains result sets one by one until returning zero rows.
  - `dblink_cancel_query(connname)` requests cancellation; `dblink_error_message(connname)` retrieves the last libpq error string.
- **Cursor-Based Chunked Fetching**:
  - `dblink_open(connname, cursorname, sql [, fail_on_error])` opens a remote cursor (starting a remote transaction block if none is active), `dblink_fetch(connname, cursorname, howmany)` pulls bounded row batches without materializing the entire remote result in local memory, and `dblink_close(connname, cursorname)` releases the cursor.

## 3. Security Boundaries and Spec-Gen Invariants (H465)

- **Credential-Access Guard (`dblink_connect` vs. `dblink_connect_u`)**:
  - Non-superusers calling `dblink_connect` MUST supply an explicit password in `connstr` (or authenticate via a `FOREIGN SERVER` / `USER MAPPING` granted to them); libpq connection attempts that succeed without a password (e.g., `trust`, `peer`, or server-side `.pgpass`) are **rejected** to prevent privilege escalation using the PostgreSQL OS user's ambient credentials.
  - `dblink_connect_u` ("unsecured") permits passwordless authentication and has `EXECUTE` revoked from `PUBLIC` by default (superuser-only unless explicitly granted).
- **Extension & SQL Test Targets**:
  1. Verify `dblink(connname, sql)` without an explicit `AS alias(col type, ...)` fails with a record-type definition error.
  2. Verify non-superuser `dblink_connect` rejects a passwordless local `trust`/`peer` connection string while `dblink_connect_u` is denied by default `EXECUTE` privileges.
  3. Verify `dblink_send_query` + `dblink_get_result` drains all result sets cleanly and `dblink_disconnect` removes the entry from `dblink_get_connections()`.
  4. Verify `dblink_exec` commits autonomously on the remote side even when the local transaction rolls back.
- **Primary Source**: PostgreSQL Documentation, *F.12. dblink* -- https://www.postgresql.org/docs/current/dblink.html
