# Research Supplement: PostgreSQL `pg_ident_file_mappings` System View

- **Batch**: `21513-b402` (Track H, cells `H532-H534`)
- **Primary Sources**:
  - PostgreSQL Documentation -- `pg_ident_file_mappings`: <https://www.postgresql.org/docs/current/view-pg-ident-file-mappings.html>
  - PostgreSQL Documentation -- User Name Maps (`pg_ident.conf`): <https://www.postgresql.org/docs/current/auth-username-maps.html>

## 1. Purpose, Access Control, and Reload Behavior

The `pg_ident_file_mappings` system view summarizes every non-empty, non-comment line in PostgreSQL's client user-name mapping file (`pg_ident.conf`, including any `include` directives). Like `pg_file_settings`, it reflects the **current on-disk file contents** rather than the map table last loaded by the server (which updates at startup or on `SIGHUP`), and is readable only by superusers by default.

## 2. Schema and Regex Validation Pitfalls

- **Columns**: `map_number` (`int4`, priority-ordered index if valid, otherwise `NULL`), `file_name` (`text`), `line_number` (`int4`), `map_name` (`text`), `sys_name` (`text`, detected external client user name), `pg_username` (`text`, requested database role), and `error` (`text`, non-`NULL` when the line failed parsing, in which case typically only `line_number` and `error` are populated).
- **Regex Anchoring & Backreferences**: When `pg_ident.conf` maps external identities (`map=map-name` in `pg_hba.conf`), a leading `/` introduces a regular expression; unanchored patterns match substrings unless bounded with `^` and `$`, and when the database-username field itself is a regex, `\1` backreferences to captures from `sys_name` are not supported.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the PostgreSQL documentation URLs resolve.
