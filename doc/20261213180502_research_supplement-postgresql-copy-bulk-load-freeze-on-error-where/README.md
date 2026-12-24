# Research Supplement: PostgreSQL `COPY` -- Bulk Loading, `FREEZE`, `ON_ERROR` & `WHERE`

- **Batch**: `21513-b121` (`code-producer-seat`)
- **Track / Cells**: Track H (`H157`-`H159`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL `COPY` bulk data ingestion options, `FREEZE` visibility optimizations, and resilient malformed-row handling (`ON_ERROR`, `REJECT_LIMIT`, `LOG_VERBOSITY`) from [PostgreSQL Documentation: `COPY`](https://www.postgresql.org/docs/current/sql-copy.html) and the [PostgreSQL 17 Release Notes](https://www.postgresql.org/docs/17/release-17.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Server-Side File/Program vs. Client `STDIN`/`STDOUT` & `WHERE` Filtering

- **Streaming Bulk Path**: `COPY FROM` appends rows directly into a table bypassing per-row SQL parsing and planning overhead; `COPY TO` streams a table or `(SELECT ...)` query result out in `text`, `csv`, or `binary` formats.
- **Privilege Boundary**: Specifying a filesystem filename or `PROGRAM 'command'` runs under the PostgreSQL server OS user and requires superuser or `pg_read_server_files` / `pg_write_server_files` / `pg_execute_server_program` privileges; unprivileged application clients stream data over the wire protocol via `COPY ... FROM STDIN` / `TO STDOUT`.
- **Inline `WHERE` Filtering**: `COPY FROM ... WHERE condition` evaluates a row predicate during load so unwanted input rows are skipped without staging them in a temporary table.

### 2.2 `FREEZE` Optimization & `ON_ERROR` Resilience

- **`FREEZE`**: `COPY ... WITH (FREEZE true)` marks inserted tuples as already frozen (bypassing a subsequent full-table `VACUUM FREEZE` rewrite) when the target table was created or truncated in the **same subtransaction**.
- **`ON_ERROR` & `REJECT_LIMIT`**: Historically, any malformed data-type conversion error aborted the entire `COPY FROM` transaction (`ON_ERROR stop`, default). Modern PostgreSQL adds `ON_ERROR ignore` (introduced in PostgreSQL 17, along with `LOG_VERBOSITY` and skipped-row progress reporting) and `REJECT_LIMIT maxerror` (bounding maximum tolerated bad rows before aborting) so bulk ETL loads can tolerate bounded dirty input without rolling back millions of valid rows.

## 3. Architecture & Operational Guardrails

| Hazard                                                          | Root Cause                                                                          | Guardrail                                                                                                           |
| --------------------------------------------------------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Post-load autovacuum storm rewriting freshly bulk-loaded tables | Running `COPY FROM` into a new/truncated table without `FREEZE`                     | Create or `TRUNCATE` the table in the same transaction and load with `COPY ... (FREEZE true)` followed by `ANALYZE` |
| Full ETL batch rollback on a single malformed CSV row           | Running `COPY FROM` with default `ON_ERROR stop` on unvalidated external feeds      | Use `ON_ERROR ignore` paired with a strict `REJECT_LIMIT` and `LOG_VERBOSITY verbose` to quarantine bad rows safely |
| Server-side path traversal or arbitrary command execution       | Granting `pg_read_server_files` or `pg_execute_server_program` to application roles | Use client-streamed `COPY ... FROM STDIN` / `TO STDOUT` for application roles instead of server-side file paths     |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`COPY` -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/sql-copy.html)
- [Release 17 (`COPY ON_ERROR ignore`, `LOG_VERBOSITY`) -- PostgreSQL Documentation](https://www.postgresql.org/docs/17/release-17.html)
