# Research Supplement: PostgreSQL `pg_rules` System View

- **Batch**: `21513-b429` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H568-H570`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - PostgreSQL Documentation (Section 53.24, `pg_rules`): https://www.postgresql.org/docs/current/view-pg-rules.html

## 1. Purpose and Scope

The `pg_rules` system view exposes user-defined query rewrite rules stored in `pg_rewrite`, joined with schema and relation names from `pg_namespace` and `pg_class`.

**Important Scope Exclusion**: `pg_rules` explicitly **excludes** the internal `ON SELECT` rewrite rules that implement regular views and materialized views. Those definitions are exposed instead through `pg_views` and `pg_matviews`.

## 2. Column Reference

| Column       | Type   | Catalog Reference      | Semantics                                       |
| ------------ | ------ | ---------------------- | ----------------------------------------------- |
| `schemaname` | `name` | `pg_namespace.nspname` | Name of the schema containing the target table. |
| `tablename`  | `name` | `pg_class.relname`     | Name of the table the rule applies to.          |
| `rulename`   | `name` | `pg_rewrite.rulename`  | Name of the rewrite rule.                       |
| `definition` | `text` | --                     | Reconstructed `CREATE RULE` command text.       |

## 3. Operational and Migration Audit Patterns

- **Trigger vs. Rule Audits**: Query rewrite rules alter parse trees before planning and can introduce subtle side effects with volatile expressions (`nextval`, `random()`, `now()`) or multi-statement rewrites. Auditing `pg_rules` (filtering out system schemas `pg_catalog` and `information_schema`) surfaces legacy `ON INSERT`/`ON UPDATE`/`ON DELETE` rules that are candidates for migration to triggers or updatable views.
- **Complete Rewrite Inventory**: Because `pg_rules` omits view/matview `ON SELECT` rules, combine `pg_rules`, `pg_views`, and `pg_matviews` (or query `pg_rewrite` directly) when building a complete catalog inventory of all rewrite entries.
- **DDL Reconstruction**: `definition` is reconstructed from the stored rule representation rather than preserving original whitespace or SQL comments verbatim.

## 4. Verification Checklist (Integrator)

- Confirm the PostgreSQL documentation URL above resolves cleanly and matches the 4 columns listed.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
