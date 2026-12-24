# Research Supplement: PostgreSQL `pg_views` System View

- **Batch**: `21513-b432` (`code-producer-seat`)
- **Track / Cells**: Track H (`H571-H573`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.postgresql.org/docs/current/view-pg-views.html

## 1. Purpose and Scope

In PostgreSQL (Section 53.39 in PostgreSQL 19 documentation), the system view `pg_views` provides human-readable access to metadata and reconstructed SQL definitions for every regular view in the current database. Unlike querying `pg_class` and `pg_rewrite` directly, `pg_views` resolves schema names, owner role names, and decompiled `SELECT` query definitions in a single catalog view.

## 2. Schema and Column Reference

Per the PostgreSQL documentation (`Table 53.39. pg_views Columns`), `pg_views` exposes four columns:

| Column       | Type   | Catalog Reference           | Description                                        |
| ------------ | ------ | --------------------------- | -------------------------------------------------- |
| `schemaname` | `name` | `pg_namespace.nspname`      | Name of the schema containing the view.            |
| `viewname`   | `name` | `pg_class.relname`          | Name of the view.                                  |
| `viewowner`  | `name` | `pg_authid.rolname`         | Name of the role that owns the view.               |
| `definition` | `text` | Reconstructed via ruleutils | View definition as a reconstructed `SELECT` query. |

## 3. Operational and Engineering Notes

- **Reconstructed Definitions**: The `definition` column is not stored verbatim as the original DDL text submitted by the user; PostgreSQL reconstructs it from the parsed rewrite rule tree (`pg_get_viewdef`). As a result, identifier quoting, explicit type casts, and schema qualification reflect PostgreSQL's canonical pretty-printing rather than the original formatting or comments.
- **Regular Views vs. Materialized Views**: `pg_views` lists regular views (`relkind = 'v'`). Materialized views (`relkind = 'm'`) are surfaced separately in `pg_matviews`, while rewrite rules are inspected via `pg_rules`.
- **Schema Introspection**: Filtering `schemaname NOT IN ('pg_catalog', 'information_schema')` isolates application-defined views during migration audits, dependency graph construction, or schema drift checks.
- **Privilege Awareness**: Reading `pg_views` returns metadata for views visible in the database; inspecting view definitions does not execute the underlying query, though callers auditing access control should cross-check `reloptions` (such as `security_invoker` and `security_barrier`) in `pg_class`.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm primary source URL resolves, check column names/types against current PostgreSQL documentation, and run repository markdown/link checks if configured.
