# PostgreSQL `pg_parameter_acl` System Catalog

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track H (`H814-H816`)
- Batch: `21513-b617` (`code-producer-seat`)

## Overview

The PostgreSQL system catalog `pg_parameter_acl` (Section 52.36 of the PostgreSQL documentation) records configuration parameters (GUCs) for which explicit non-default access privileges have been granted (via `GRANT SET` or `GRANT ALTER SYSTEM ON PARAMETER ... TO ...`). Unlike most database-local system catalogs, `pg_parameter_acl` is **physically shared across all databases of a cluster** (one copy per cluster).

## Schema & Storage Semantics

| Column    | Type        | Meaning                                                                                              |
| --------- | ----------- | ---------------------------------------------------------------------------------------------------- |
| `oid`     | `oid`       | Row identifier for the parameter ACL entry.                                                          |
| `parname` | `text`      | Name of the configuration parameter for which privileges are granted.                                |
| `paracl`  | `aclitem[]` | Access privilege list (Section 5.9 ACL format) detailing granted `SET` / `ALTER SYSTEM` permissions. |

## Key Properties & Operational Guidance

1. **Sparse Representation**:
   - No row is created in `pg_parameter_acl` for configuration parameters that retain their default privileges; rows exist only for parameters whose privileges have been explicitly modified.
2. **Cluster-Wide Scope**:
   - Because `pg_parameter_acl` is shared cluster-wide, granting `SET` or `ALTER SYSTEM` on a superuser-only or restricted parameter to a delegated administrative role takes effect across the entire PostgreSQL cluster, not just the database where the `GRANT` ran.
3. **Least-Privilege Delegation & Auditing**:
   - Delegating specific GUCs via `GRANT SET ON PARAMETER` / `GRANT ALTER SYSTEM ON PARAMETER` avoids handing out full `SUPERUSER` privileges to operational or observability roles.
   - Audit `pg_parameter_acl` alongside `pg_db_role_setting` and `pg_authid` during security reviews and cluster upgrades (preserving global objects via `pg_dumpall --globals-only`) to ensure delegated parameter privileges remain minimal and intentional.

## Primary Sources

- PostgreSQL Documentation -- Section 52.36 `pg_parameter_acl`: https://www.postgresql.org/docs/current/catalog-pg-parameter-acl.html
- PostgreSQL Documentation -- Section 52.1 System Catalogs Overview: https://www.postgresql.org/docs/current/catalogs-overview.html
