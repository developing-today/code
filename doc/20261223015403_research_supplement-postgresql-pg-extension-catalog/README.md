# Research Supplement: PostgreSQL System Catalog -- `pg_extension`

- **Batch**: `21513-b562` (Track H, items `H745-H747`)
- **Primary Reference**:
  - [PostgreSQL Documentation: 52.22. pg_extension](https://www.postgresql.org/docs/current/catalog-pg-extension.html)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

In PostgreSQL (Documentation Section 52.22, cross-referenced to Section 36.17 on packaging related objects into an extension), the `pg_extension` system catalog tracks all extensions currently installed in the database.

## 2. Schema and Column Semantics

`pg_extension` defines eight columns:

- `oid` (`oid`): Unique row identifier for the installed extension.
- `extname` (`name`): Extension name (database-global; extension names are never schema-qualified).
- `extowner` (`oid`, references `pg_authid.oid`): Role OID of the extension owner.
- `extnamespace` (`oid`, references `pg_namespace.oid`): Schema containing the extension's exported objects.
- `extrelocatable` (`bool`): `true` if the extension can be relocated to another schema via `ALTER EXTENSION ... SET SCHEMA`.
- `extversion` (`text`): Installed version string of the extension.
- `extconfig` (`oid[]`, references `pg_class.oid`): Array of `regclass` OIDs for the extension's configuration table(s), or `NULL` if none.
- `extcondition` (`text[]`): Array of `WHERE`-clause filter conditions corresponding to `extconfig` tables (controlling which rows `pg_dump` includes), or `NULL` if none.

## 3. Subtle `extnamespace` Semantics

PostgreSQL documentation highlights an important distinction for `extnamespace`: unlike most catalogs carrying a namespace column, `extnamespace` does not imply that the extension itself belongs to that schema (extension names are always database-wide and never schema-qualified). Instead, `extnamespace` records the schema containing most or all of the extension's objects. When `extrelocatable` is `true`, PostgreSQL enforces that `extnamespace` contains every schema-qualifiable object belonging to the extension.

## 4. Relevance to developing-today/code

For PostgreSQL database provisioning, backup verification, and migration tooling in `developing-today/code`:

1. Inspect `extname`, `extversion`, and `extnamespace` in `pg_extension` during pre-flight checks to ensure required extensions (such as `pgcrypto`, `citext`, or `pg_trgm`) match expected versions and target schemas before running migrations.
2. Check `extconfig` and `extcondition` when auditing `pg_dump` completeness for extensions that maintain user-editable configuration tables.
