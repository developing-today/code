# PostgreSQL createdb: CLI Options, Locale Providers, and WAL_LOG vs. FILE_COPY Strategy

- **Batch**: `21513-b312` (`Track H`, cells `H412`-`H414`)
- **Primary Source**: https://www.postgresql.org/docs/current/app-createdb.html
- **Related Reference**: https://www.postgresql.org/docs/current/sql-createdatabase.html
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Execution Model and Privilege Requirements

`createdb` is a PostgreSQL client utility wrapping the SQL `CREATE DATABASE` statement. Executing it requires either superuser privileges or the `CREATEDB` role attribute. By default, the new database is cloned from `template1` and owned by the connecting user (assigning ownership to another role via `-O`/`--owner` requires permission to `SET ROLE` to that target role).

## 2. Core Database Provisioning Options

- **`-T template`, `--template=template`**: Selects the source template database (defaults to `template1`; use `template0` when overriding encoding or locale settings that differ from `template1`).
- **`-E encoding`, `--encoding=encoding`**: Sets the character encoding scheme (for example, `UTF8`).
- **`-O owner`, `--owner=owner`**: Sets the owning database role.
- **`-D tablespace`, `--tablespace=tablespace`**: Assigns the default tablespace for objects created in the new database.
- **Locale Providers (`--locale-provider={builtin|libc|icu}`)**:
  - `builtin`: Supports `C`, `C.UTF-8`, and `PG_UNICODE_FAST` via `--builtin-locale`.
  - `libc`: Uses OS `LC_COLLATE` and `LC_CTYPE` settings.
  - `icu`: Uses ICU collation identifiers (`--icu-locale`) and optional customization rules (`--icu-rules`) when PostgreSQL is built with ICU support.

## 3. Creation Strategy (`-S`, `--strategy`)

`createdb` exposes the `CREATE DATABASE ... STRATEGY` option (case-insensitive) controlling how template data files are copied:

- **`WAL_LOG` (default)**: Copies the template database block by block, logging each block to the write-ahead log (WAL). This is the most efficient strategy for small template databases (such as `template1`) and avoids forcing checkpoints.
- **`FILE_COPY`**: Copies template files directly at the filesystem level (governed by `file_copy_method`). It emits far less WAL volume when cloning very large template databases, but forces checkpoints that can negatively impact overall system I/O performance on busy instances.

## 4. Operational Invariants for Spec-Gen Tooling

- Always pair `-T template0` with explicit `-E UTF8` and `--locale-provider` flags in deterministic provisioning scripts so database collation never drifts with host OS locale defaults.
- Default to `WAL_LOG` for standard template cloning, reserving `FILE_COPY` for large pre-seeded template databases during controlled maintenance windows.
