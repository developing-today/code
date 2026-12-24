# Research Supplement: PostgreSQL `pg_seclabel` System Catalog

- **Batch**: `21513-b611` (`Track H`, cells `H808-H810`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - PostgreSQL Documentation: `pg_seclabel` -- https://www.postgresql.org/docs/current/catalog-pg-seclabel.html
  - PostgreSQL Documentation: `pg_seclabels` View -- https://www.postgresql.org/docs/current/view-pg-seclabels.html

## 1. Purpose and Scope

`pg_catalog.pg_seclabel` stores security labels attached to per-database PostgreSQL objects (such as tables, columns, functions, schemas, and views) managed via the `SECURITY LABEL` SQL command and loadable mandatory-access-control providers (such as `sepgsql`). Unlike `pg_shseclabel` (which is shared across an entire cluster for databases, roles, and tablespaces), `pg_seclabel` is local to each database.

## 2. Catalog Schema (`pg_seclabel`)

`pg_seclabel` defines five columns:

- `objoid` (`oid`): OID of the database object to which the security label applies.
- `classoid` (`oid`, references `pg_class.oid`): OID of the system catalog containing the object.
- `objsubid` (`int4`): column number when labeling a specific table column (while `objoid`/`classoid` identify the parent table); `0` for all other object types.
- `provider` (`text`): name of the security label provider that owns the label.
- `label` (`text`): provider-interpreted security label string.

## 3. Human-Readable Inspection (`pg_seclabels`)

Because raw OIDs in `pg_seclabel` require joining across multiple catalogs, PostgreSQL exposes the `pg_catalog.pg_seclabels` system view. In addition to `objoid`, `classoid`, `objsubid`, `provider`, and `label`, `pg_seclabels` resolves:

- `objtype` (`text`): human-readable object kind.
- `objnamespace` (`oid`, nullable): schema OID when the labeled object belongs to a namespace, or `NULL` otherwise.
- `objname` (`text`): resolved object name.
