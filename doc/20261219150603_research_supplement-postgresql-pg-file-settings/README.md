# Research Supplement: PostgreSQL `pg_file_settings` System View

- **Batch**: `21513-b400` (Track H, cells `H529-H531`)
- **Primary Sources**:
  - PostgreSQL Documentation -- `pg_file_settings`: <https://www.postgresql.org/docs/current/view-pg-file-settings.html>
  - PostgreSQL Documentation -- Setting Parameters: <https://www.postgresql.org/docs/current/config-setting.html>

## 1. Purpose and Access Scope

`pg_file_settings` parses and reports the **current on-disk contents** of PostgreSQL's configuration files (`postgresql.conf`, `postgresql.auto.conf` written by `ALTER SYSTEM`, and included sub-files) rather than the live settings last applied by the server (which are inspected via `pg_settings`). By default, `pg_file_settings` is readable only by superusers.

## 2. Diagnostic Columns and `SIGHUP` Pre-Testing

Operators query `pg_file_settings` to pre-validate edits before issuing a reload or to diagnose why a `SIGHUP` signal did not produce the expected parameter change:

- **`sourcefile` (`text`) & `sourceline` (`int4`)**: Exact file path and line number of each configuration entry.
- **`applied` (`bool`)**: `true` when the entry can be applied successfully.
- **`error` (`text`)**: Non-null diagnostic message explaining why an entry could not be applied (syntax error, invalid value, or unrecognized parameter).
- **Non-Error Overrides**: An entry can report `applied = false` with `error IS NULL` when a subsequent entry for the same parameter overrides it; PostgreSQL treats this as a normal override rather than a configuration error.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the PostgreSQL documentation URLs resolve.
