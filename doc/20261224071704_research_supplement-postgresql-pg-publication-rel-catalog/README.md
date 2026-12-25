# PostgreSQL System Catalog: `pg_publication_rel`

- **Primary Source**: [PostgreSQL Documentation -- `pg_publication_rel` (Section 52.42)](https://www.postgresql.org/docs/current/catalog-pg-publication-rel.html)
- **Batch / Track**: `21513-b621` / Track H (`H820-H822`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Purpose

The `pg_publication_rel` system catalog records the **many-to-many mapping** between relations (`pg_class`) and logical replication publications (`pg_publication`) in a database. Beyond simple table membership, `pg_publication_rel` captures per-table replication exclusions (`EXCEPT`), row-filtering expressions (`WHERE (...)`), and published column subsets (`(col1, col2)`).

## 2. Columns and Semantics

| Column     | Type           | References            | Description                                                                                                                                  |
| ---------- | -------------- | --------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `oid`      | `oid`          | --                    | Row identifier                                                                                                                               |
| `prpubid`  | `oid`          | `pg_publication.oid`  | Reference to the logical replication publication                                                                                             |
| `prrelid`  | `oid`          | `pg_class.oid`        | Reference to the target table relation                                                                                                       |
| `prexcept` | `bool`         | --                    | `true` when the table is excluded from the publication (`EXCEPT`)                                                                            |
| `prqual`   | `pg_node_tree` | --                    | Serialized (`nodeToString()`) expression tree for the table's publication row filter, or `NULL` if unfiltered                                |
| `prattrs`  | `int2vector`   | `pg_attribute.attnum` | Array of attribute numbers identifying published columns (e.g., `1 3` for the 1st and 3rd columns), or `NULL` when all columns are published |

## 3. Operational and Query Takeaways

- **Human-Friendly View**: PostgreSQL exposes `pg_publication_tables` (Section 53.20) as a user-friendly view over `pg_publication`, `pg_publication_rel`, and `pg_publication_namespace` that deparses `prqual` and resolves `prattrs` column names.
- **Replication Audits**: Inspecting `prexcept`, `prqual`, and `prattrs` directly is essential when verifying partial-table logical replication policies, checking whether a schema change drops a filtered column, or auditing `FOR ALL TABLES ... EXCEPT` exclusions.
