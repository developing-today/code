# PostgreSQL System Catalog: `pg_tablespace`

- **Track**: Track H (`H772-H774`)
- **Batch**: `21513-b583` (`code-producer-seat`)
- **Primary Source**: PostgreSQL Documentation, _52.56. `pg_tablespace`_ (`https://www.postgresql.org/docs/current/catalog-pg-tablespace.html`).

## 1. Cluster-Wide Scope and Built-In Tablespaces

`pg_tablespace` stores information about tablespaces, which map database objects (tables, indexes, temporary files) to distinct physical filesystem locations to control disk layout and I/O isolation.

- **Shared Catalog**: Unlike most PostgreSQL system catalogs, `pg_tablespace` is **shared across all databases in a cluster** -- there is exactly one `pg_tablespace` per cluster, not one per database.
- **Default Entries**: Every cluster initializes two built-in tablespaces: `pg_default` (OID `1663`) and `pg_global` (OID `1664`, used for shared system catalogs).

## 2. Column Schema

| Column       | Type        | References      | Description                                                                                                                                    |
| :----------- | :---------- | :-------------- | :--------------------------------------------------------------------------------------------------------------------------------------------- |
| `oid`        | `oid`       | --              | Row identifier for the tablespace.                                                                                                             |
| `spcname`    | `name`      | --              | Tablespace name.                                                                                                                               |
| `spcowner`   | `oid`       | `pg_authid.oid` | Owner of the tablespace (typically the role that created it).                                                                                  |
| `spcacl`     | `aclitem[]` | --              | Access privileges governing `CREATE` rights in the tablespace.                                                                                 |
| `spcoptions` | `text[]`    | --              | Tablespace-level storage/planner options as `"keyword=value"` strings (e.g., `seq_page_cost`, `random_page_cost`, `effective_io_concurrency`). |

## 3. Operational and Spec-Gen Invariants

- **Physical Path Resolution**: `pg_tablespace` intentionally does not store the filesystem path as a catalog column (since PostgreSQL 9.2); inspect paths via `pg_tablespace_location(oid)` (returning empty string for `pg_default` and `pg_global`, and symlink targets under `$PGDATA/pg_tblspc/<oid>` for user-defined tablespaces).
- **Cluster-Wide Impact**: Because `pg_tablespace` is shared cluster-wide, `ALTER TABLESPACE ... SET (...)` or ownership/ACL changes immediately affect all databases referencing that tablespace.
- **Planner Cost Calibration**: Audit `spcoptions` (`random_page_cost`, `seq_page_cost`, `effective_io_concurrency`) when mixing NVMe/SSD and rotational-disk tablespaces in the same cluster.
