# Research Supplement: PostgreSQL `pg_tables` System View

- **Batch**: `21513-b436` (`code-producer-seat`)
- **Track / Cells**: Track H (`H577-H579`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.postgresql.org/docs/current/view-pg-tables.html

## 1. Purpose and Scope

In PostgreSQL (Section 53.34 in PostgreSQL 19 documentation), the system view `pg_tables` provides a high-level summary of every regular/partitioned table in the current database, resolving schema, owner, tablespace, and key boolean feature flags from `pg_class`.

## 2. Schema and Column Reference

Per `Table 53.34. pg_tables Columns`, `pg_tables` exposes eight columns:

| Column        | Type   | Catalog Reference         | Description                                                           |
| ------------- | ------ | ------------------------- | --------------------------------------------------------------------- |
| `schemaname`  | `name` | `pg_namespace.nspname`    | Name of schema containing the table.                                  |
| `tablename`   | `name` | `pg_class.relname`        | Name of the table.                                                    |
| `tableowner`  | `name` | `pg_authid.rolname`       | Name of the role that owns the table.                                 |
| `tablespace`  | `name` | `pg_tablespace.spcname`   | Name of tablespace containing the table (`NULL` if database default). |
| `hasindexes`  | `bool` | `pg_class.relhasindex`    | `true` if the table has (or recently had) any indexes.                |
| `hasrules`    | `bool` | `pg_class.relhasrules`    | `true` if the table has (or once had) rules.                          |
| `hastriggers` | `bool` | `pg_class.relhastriggers` | `true` if the table has (or once had) triggers.                       |
| `rowsecurity` | `bool` | `pg_class.relrowsecurity` | `true` if row-level security (RLS) is enabled on the table.           |

## 3. Operational and Engineering Notes

- **Sticky Boolean Flags (`hasindexes`, `hasrules`, `hastriggers`)**: Because these columns mirror `pg_class.relhas*` flags, `true` means the table has _or previously had_ indexes/rules/triggers (e.g., `relhasindex` is cleared by `VACUUM`, not immediately upon `DROP INDEX`). Exact audits should check `pg_indexes`, `pg_rules`, or `pg_trigger` directly.
- **RLS Auditing**: `rowsecurity` makes `pg_tables` a fast single-query audit source for verifying that row-level security is enabled across all application schemas (`schemaname NOT IN ('pg_catalog', 'information_schema')`), paired with `pg_policies` for policy inspection.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm primary PostgreSQL documentation URL resolves and verify all eight columns against Table 53.34.
