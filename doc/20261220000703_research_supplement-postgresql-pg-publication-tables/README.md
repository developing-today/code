# Research Supplement: PostgreSQL 19 System View `pg_publication_tables`

- **Batch / Cell**: `21513-b418` / Track H (`H553-H555`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [PostgreSQL 19 Documentation: Section 53.20 `pg_publication_tables`](https://www.postgresql.org/docs/current/view-pg-publication-tables.html)

## 1. Purpose and Expansion Semantics

The `pg_publication_tables` system view reports the effective mapping between logical replication publications and the tables they publish. Unlike the underlying catalog `pg_publication_rel` (which only stores explicitly listed table relations), `pg_publication_tables` dynamically expands publications defined with `FOR ALL TABLES` and `FOR TABLES IN SCHEMA`, emitting one row per eligible table along with its effective column list and row filter expression.

## 2. Schema Reference (Table 53.20)

| Column       | Type     | References               | Description                                                                                                                |
| ------------ | -------- | ------------------------ | -------------------------------------------------------------------------------------------------------------------------- |
| `pubname`    | `name`   | `pg_publication.pubname` | Name of the publication.                                                                                                   |
| `schemaname` | `name`   | `pg_namespace.nspname`   | Name of the schema containing the table.                                                                                   |
| `tablename`  | `name`   | `pg_class.relname`       | Name of the published table.                                                                                               |
| `attnames`   | `name[]` | `pg_attribute.attname`   | Names of table columns included in the publication; contains all table columns when no explicit column list was specified. |
| `rowfilter`  | `text`   | --                       | Human-readable expression for the table's publication qualifying condition (`WHERE` clause), or null when unfiltered.      |

## 3. Operational Considerations for Logical Replication

- **Effective Allowlist Inspection**: Querying `SELECT pubname, schemaname, tablename, attnames, rowfilter FROM pg_publication_tables` gives the resolved publication surface without manually decoding `pg_publication_rel.prattrs` or `pg_publication_rel.prqual` node trees.
- **Column Lists and Replica Identity**: When a publication restricts `attnames` and replicates `UPDATE`/`DELETE` operations, the replica identity columns must be present in `attnames`. Adding new columns to a table later does not automatically add them to an explicit column list; `ALTER PUBLICATION ... SET TABLE` is required to update membership.
- **Multi-Publication Subscriptions**: Subscribers consuming multiple publications should audit `pg_publication_tables` to ensure the same table is not published with conflicting column lists across subscribed publications.

## 4. Relevance to `developing-today/code`

Auditing effective replicated table/column surfaces and row filters via `pg_publication_tables` provides a clean model for schema-contract verification and CDC / replication health checks in `developing-today/code`.

## 5. Verification Checklist for Integrator

- Verify the PostgreSQL documentation URL resolves and column definitions match Section 53.20.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
