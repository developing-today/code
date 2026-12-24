# Research Supplement: PostgreSQL `pg_indexes` System View

- **Batch**: `21513-b434` (`code-producer-seat`)
- **Track / Cells**: Track H (`H574-H576`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.postgresql.org/docs/current/view-pg-indexes.html

## 1. Purpose and Scope

In PostgreSQL (Section 53.13 in PostgreSQL 19 documentation), the system view `pg_indexes` provides convenient read access to metadata and reconstructed `CREATE INDEX` definitions for every index in the current database.

## 2. Schema and Column Reference

Per `Table 53.13. pg_indexes Columns`, `pg_indexes` exposes five columns:

| Column       | Type   | Catalog Reference       | Description                                                                     |
| ------------ | ------ | ----------------------- | ------------------------------------------------------------------------------- |
| `schemaname` | `name` | `pg_namespace.nspname`  | Name of schema containing the table and index.                                  |
| `tablename`  | `name` | `pg_class.relname`      | Name of the table the index belongs to.                                         |
| `indexname`  | `name` | `pg_class.relname`      | Name of the index.                                                              |
| `tablespace` | `name` | `pg_tablespace.spcname` | Name of tablespace containing the index (`NULL` if using the database default). |
| `indexdef`   | `text` | Reconstructed DDL       | Reconstructed `CREATE INDEX` command (via `pg_get_indexdef`).                   |

## 3. Operational and Engineering Notes

- **Canonical DDL Reconstruction**: Like `pg_views.definition`, `indexdef` is reconstructed from catalog metadata (`pg_index`, `pg_class`, `pg_am`) rather than stored as raw user-submitted text. It accurately reflects access method (`USING btree`, `gin`, `gist`, etc.), expression columns, operator classes, `INCLUDE` columns, and partial `WHERE` predicates.
- **Validity and Readiness Caveat**: `pg_indexes` does not expose `pg_index.indisvalid` or `pg_index.indisready`. When auditing after `CREATE INDEX CONCURRENTLY` failures, operators must join `pg_index` (or query `pg_index` directly) to detect invalid indexes that still consume disk space and write overhead.
- **Tablespace NULL Semantics**: A `NULL` `tablespace` value indicates the index resides in the database's default tablespace, not a missing tablespace.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm primary PostgreSQL documentation URL resolves and verify column list against Table 53.13.
