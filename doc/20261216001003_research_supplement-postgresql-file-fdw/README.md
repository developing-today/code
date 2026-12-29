# PostgreSQL `contrib/file_fdw`: Foreign Data Wrapper for Server Files and Programs

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track H (`H301`-`H303`)
- **Batch**: `21513-b229` (`code-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Setup

`file_fdw` exposes local server-side files or the stdout of server-side commands as **read-only** PostgreSQL foreign tables using the same parser engine as `COPY FROM` (for example, querying PostgreSQL CSV activity logs directly via SQL):

```sql
CREATE EXTENSION file_fdw;
CREATE SERVER pglog FOREIGN DATA WRAPPER file_fdw;

CREATE FOREIGN TABLE films (
    code char(5) NOT NULL,
    title text NOT NULL,
    rating text OPTIONS (force_null 'true')
) SERVER pglog
OPTIONS (filename 'films/db.csv', format 'csv', header 'true');
```

## 2. Table-Level and Column-Level Options

- **Source Selection (mutually exclusive; exactly one required)**:
  - `filename`: Path on the database server filesystem (relative paths resolve against the PostgreSQL data directory).
  - `program`: Shell command executed on the server whose stdout is parsed identically to `COPY FROM PROGRAM`.
- **Format & Parsing Options** (mirroring `COPY`): `format`, `header`, `delimiter`, `quote`, `escape`, `null`, `default`, `encoding`, `on_error`, and `reject_limit`. Boolean `COPY` flags accept `'true'` / `'false'`.
- **Column-Level Options**:
  - `force_not_null`: Prevents matching the column's values against the table-level `null` string.
  - `force_null`: Matches quoted values against the `null` string and converts them to SQL `NULL` (by default only unquoted values match).

## 3. Execution, Planning, and Read-Only Constraints

- **Read-Only**: `INSERT`, `UPDATE`, and `DELETE` are not supported against `file_fdw` foreign tables.
- **Full-Scan Semantics & `EXPLAIN`**: Every query scans the underlying file or re-executes `program` from start to finish (no indexes). `EXPLAIN` prints the target `filename` or `program` and, for regular files (unless `COSTS OFF`), reports the file size in bytes used for planner cost estimation.

## 4. Security Guardrails

1. Restrict `CREATE FOREIGN TABLE` with `filename` or `program` to superusers or roles explicitly granted `pg_read_server_files` / `pg_execute_server_program` per PostgreSQL's predefined-role model.
2. Always use fixed, static command strings for `program` options; never interpolate untrusted user input into `program` definitions to prevent OS command injection.
3. Prefer `on_error` + `reject_limit` when querying externally produced CSV/log files so single malformed lines do not abort diagnostic queries unexpectedly.

## 5. Primary Sources

- PostgreSQL Documentation, Appendix F.15 `file_fdw`: https://www.postgresql.org/docs/current/file-fdw.html
