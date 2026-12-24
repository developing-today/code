# Research Supplement: PostgreSQL `pg_cursors` System View

- **Batch**: `21513-b398` (Track H, cells `H526-H528`)
- **Primary Sources**:
  - PostgreSQL Documentation -- `pg_cursors` (Section 53.7): <https://www.postgresql.org/docs/current/view-pg-cursors.html>
  - PostgreSQL Documentation -- `DECLARE`: <https://www.postgresql.org/docs/current/sql-declare.html>
  - PostgreSQL Documentation -- `CLOSE`: <https://www.postgresql.org/docs/current/sql-close.html>

## 1. Cursor Sources and Lifetime

`pg_cursors` is a read-only system view listing all cursors currently open in the active session regardless of how they were created:

- SQL `DECLARE` statements (portal name equals cursor name; cursors are open immediately upon declaration, with no server-side `OPEN` command).
- Frontend/backend extended query protocol `Bind` messages (portals).
- Server Programming Interface (SPI) calls, including internal cursors created by procedural languages.

Non-holdable cursors (`WITHOUT HOLD`, the default) exist only until their creating transaction ends (`COMMIT` or `ROLLBACK`). Holdable cursors (`WITH HOLD`) survive `COMMIT` and remain visible in `pg_cursors` until an explicit `CLOSE` or client disconnect (though a `ROLLBACK` of the creating transaction still closes them, and `CLOSE` is not undone by rolling back a savepoint).

## 2. Columns

- **`name` (`text`)**: Session-unique name of the cursor/portal.
- **`statement` (`text`)**: Verbatim query string submitted when declaring the cursor.
- **`is_holdable` (`bool`)**: `true` if declared `WITH HOLD`, `false` otherwise.
- **`is_binary` (`bool`)**: `true` if declared `BINARY` (returning binary wire format instead of text), `false` otherwise.
- **`is_scrollable` (`bool`)**: `true` if declared `SCROLL` (allowing nonsequential/backward `FETCH`), `false` otherwise.
- **`creation_time` (`timestamptz`)**: Timestamp at which the cursor was declared.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the PostgreSQL documentation URLs resolve.
