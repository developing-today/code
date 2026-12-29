# PostgreSQL `pg_db_role_setting` System Catalog

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track H (`H811-H813`)
- Batch: `21513-b615` (`code-producer-seat`)

## Overview

The PostgreSQL system catalog `pg_db_role_setting` (Section 52.16 of the PostgreSQL documentation) records default run-time configuration variable (GUC) overrides bound to a specific database, a specific role, or a specific `(database, role)` pair. Unlike most system catalogs that are copied from the template database and remain database-local, `pg_db_role_setting` is **physically shared across all databases in a cluster** (one copy per cluster).

## Schema & Column Semantics

| Column        | Type     | Reference / Meaning                                                                                    |
| ------------- | -------- | ------------------------------------------------------------------------------------------------------ |
| `setdatabase` | `oid`    | References `pg_database.oid`; `0` if the setting applies across all databases (not database-specific). |
| `setrole`     | `oid`    | References `pg_authid.oid`; `0` if the setting applies to all roles (not role-specific).               |
| `setconfig`   | `text[]` | Array of `"name=value"` run-time configuration variable defaults applied at session startup.           |

## Precedence & Session Startup Behavior

1. **Three Override Scopes**:
   - Database-only (`setdatabase != 0`, `setrole = 0`): populated via `ALTER DATABASE ... SET`.
   - Role-only (`setdatabase = 0`, `setrole != 0`): populated via `ALTER ROLE ... SET`.
   - Combined role-in-database (`setdatabase != 0`, `setrole != 0`): populated via `ALTER ROLE ... IN DATABASE ... SET`.
2. **Cluster-Wide Visibility**:
   - Because `pg_db_role_setting` is cluster-shared, querying it from any database in the cluster exposes all database- and role-scoped GUC defaults. Joining `setdatabase` against `pg_database.oid` and `setrole` against `pg_authid.oid` (or `pg_roles.oid` for non-superusers) resolves human-readable database and role names.
3. **Backup & Migration Considerations**:
   - Database-level `pg_dump` does not capture cluster-global role settings; `pg_dumpall --globals-only` (or explicit inspection of `pg_db_role_setting`) is required to preserve role-scoped `search_path`, `statement_timeout`, `work_mem`, or `log_min_duration_statement` overrides across cluster rebuilds.

## Operational Auditing Guidance

- Audit `pg_db_role_setting` during incident response and security reviews to detect hidden `search_path`, `role`, or `statement_timeout` overrides that do not appear in `postgresql.conf` or `postgresql.auto.conf`.
- Prefer explicit `ALTER ROLE <app_role> IN DATABASE <db> SET ...` entries when isolating multi-tenant workloads on a shared cluster, and verify `setconfig` entries after role drops or database migrations.

## Primary Sources

- PostgreSQL Documentation -- Section 52.16 `pg_db_role_setting`: https://www.postgresql.org/docs/current/catalog-pg-db-role-setting.html
- PostgreSQL Documentation -- Section 52.1 System Catalogs Overview: https://www.postgresql.org/docs/current/catalogs-overview.html
