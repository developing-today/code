# PostgreSQL `pg_dumpall`: Cluster-Wide Logical Backups, `--globals-only`, Role Switching, and Portability Flags

- **Track / Cells**: Track H (`H397`-`H399`)
- **Batch / Seat**: `21513-b301` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [PostgreSQL Documentation: `pg_dumpall`](https://www.postgresql.org/docs/current/app-pg-dumpall.html)

## 1. Cluster-Wide Scope vs. Per-Database `pg_dump`

While `pg_dump` captures a single database (and supports parallel `-Fd -j` directory archives for `pg_restore`), it omits cluster-global objects shared across all databases. `pg_dumpall` emits a single plain-text SQL script (restored via `psql -X -f db.out -d postgres`) that captures:

1. **Cluster-Global Objects**: Roles (`CREATE ROLE`, memberships, passwords) and tablespaces (`CREATE TABLESPACE`).
2. **Every Database in the Cluster**: Invokes `pg_dump` sequentially for each non-template database after discovering the catalog from the initial `-l` connection database (defaults to `postgres`, falling back to `template1`).

## 2. Targeted Global-Only Extraction and Migration Patterns

In production logical backup workflows, operators commonly pair `pg_dumpall --globals-only` with per-database parallel `pg_dump -Fd -j` archives so global roles/tablespaces are restored first before parallel database loads:

| Flag                                                  | Scope / Effect                                                   | Typical Use Case                                                                               |
| ----------------------------------------------------- | ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `-g` / `--globals-only`                               | Dumps only roles and tablespaces (no databases).                 | Paired with parallel `pg_dump -Fd -j` + `pg_restore -j` for fast cluster migrations.           |
| `-r` / `--roles-only`                                 | Dumps only roles (no databases or tablespaces).                  | Migrating accounts into managed cloud PostgreSQL where custom tablespaces are disallowed.      |
| `--no-tablespaces`                                    | Omits `CREATE TABLESPACE` and tablespace assignment statements.  | Restoring onto hosts with different mount layouts or default tablespaces.                      |
| `-O` / `--no-owner`                                   | Omits `ALTER ... OWNER TO` statements.                           | Allowing non-superuser restores where the connecting user takes ownership of restored objects. |
| `--no-table-access-method` / `--no-toast-compression` | Omits explicit table access method or TOAST compression clauses. | Cross-version or storage-engine migrations using target cluster defaults.                      |

## 3. Connection, Privilege, and Durability Operational Notes

- **Multi-Connection Authentication**: Because `pg_dumpall` opens an initial connection plus one connection per database, interactive password prompts repeat for every database; use `~/.pgpass` or certificate/GSSAPI auth in automated jobs.
- **Least-Privilege Role Escalation (`--role=rolename`)**: Connects as a regular login user (`-U`) and executes `SET ROLE rolename` after authentication, supporting environments that prohibit direct superuser login.
- **Durability (`--no-sync`)**: By default `pg_dumpall` fsyncs output files safely to disk; `--no-sync` is intended only for disposable test runs and must not be used for production backups.
  | Flag | Scope / Effect | Typical Use Case |
  | --- | --- | --- |
  | `-g` / `--globals-only` | Dumps only roles and tablespaces (no databases). | Paired with parallel `pg_dump -Fd -j` + `pg_restore -j` for fast cluster migrations. |
  | `-r` / `--roles-only` | Dumps only roles (no databases or tablespaces). | Migrating accounts into managed cloud PostgreSQL where custom tablespaces are disallowed. |
  | `--no-tablespaces` | Omits `CREATE TABLESPACE` and tablespace assignment statements. | Restoring onto hosts with different mount layouts or default tablespaces. |
  | `-O` / `--no-owner` | Omits `ALTER ... OWNER TO` statements. | Allowing non-superuser restores where the connecting user takes ownership of restored objects. |
  | `--no-table-access-method` / `--no-toast-compression` | Omits explicit table access method or TOAST compression clauses. | Cross-version or storage-engine migrations using target cluster defaults. |
