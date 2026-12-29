# Research Supplement: PostgreSQL `pg_matviews` System View

- **Batch**: `21513-b427` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H565-H567`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - PostgreSQL Documentation (Section 53.15, `pg_matviews`): https://www.postgresql.org/docs/current/view-pg-matviews.html

## 1. Purpose

The `pg_matviews` system view exposes catalog metadata for every materialized view in the current PostgreSQL database, joining underlying system catalogs (`pg_class`, `pg_namespace`, `pg_authid`, and `pg_tablespace`) into a single read-friendly interface for inventory, refresh automation, and migration audits.

## 2. Column Reference

| Column         | Type   | Catalog Reference       | Semantics                                                                                                                                   |
| -------------- | ------ | ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `schemaname`   | `name` | `pg_namespace.nspname`  | Schema containing the materialized view.                                                                                                    |
| `matviewname`  | `name` | `pg_class.relname`      | Name of the materialized view.                                                                                                              |
| `matviewowner` | `name` | `pg_authid.rolname`     | Role that owns the materialized view.                                                                                                       |
| `tablespace`   | `name` | `pg_tablespace.spcname` | Tablespace storing the view (`NULL` if using the database default tablespace).                                                              |
| `hasindexes`   | `bool` | --                      | `true` if the materialized view has (or recently had) any indexes.                                                                          |
| `ispopulated`  | `bool` | --                      | `true` if the materialized view is currently populated (`WITH DATA` or refreshed); `false` if created `WITH NO DATA` and not yet refreshed. |
| `definition`   | `text` | --                      | Reconstructed `SELECT` query defining the materialized view.                                                                                |

## 3. Operational Caveats and Audit Patterns

- **`hasindexes` Lag**: `hasindexes` reflects whether the relation currently has or _recently had_ indexes (matching `pg_class.relhasindex`), so automated checks verifying whether `REFRESH MATERIALIZED VIEW CONCURRENTLY` is supported must inspect `pg_index` for a valid unique index without a `WHERE` clause rather than relying solely on `hasindexes = true`.
- **Unpopulated Views (`ispopulated = false`)**: Querying a materialized view with `ispopulated = false` raises an error until a non-concurrent `REFRESH MATERIALIZED VIEW` populates it; `REFRESH MATERIALIZED VIEW CONCURRENTLY` also requires `ispopulated = true`.
- **Default Tablespace Handling**: Treat `tablespace IS NULL` as the database default tablespace when generating DDL or capacity reports.
- **Definition Reconstruction**: `definition` is decompiled from the stored query tree (via `pg_get_viewdef`), so whitespace and comments from the original `CREATE MATERIALIZED VIEW` statement are not preserved verbatim.

## 4. Verification Checklist (Integrator)

- Confirm the PostgreSQL documentation URL above resolves cleanly and matches the 7 columns listed.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
