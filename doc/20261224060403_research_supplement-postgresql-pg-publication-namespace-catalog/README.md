# PostgreSQL System Catalog: `pg_publication_namespace`

- **Primary Source**: [PostgreSQL Documentation -- `pg_publication_namespace` (Section 52.41)](https://www.postgresql.org/docs/current/catalog-pg-publication-namespace.html) and [PostgreSQL Source Header `pg_publication_namespace.h`](https://doxygen.postgresql.org/pg__publication__namespace_8h.html)
- **Batch / Track**: `21513-b619` / Track H (`H817-H819`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Purpose

The `pg_publication_namespace` system catalog stores the **many-to-many mapping** between schemas (`pg_namespace`) and logical replication publications (`pg_publication`) within a database. It backs schema-level logical replication syntax such as `CREATE PUBLICATION ... FOR TABLES IN SCHEMA ...` and `ALTER PUBLICATION ... ADD TABLES IN SCHEMA ...`, enabling a publication to automatically replicate tables belonging to one or more target schemas without enumerating every table individually in `pg_publication_rel`.

## 2. Schema and Catalog Metadata

In PostgreSQL's catalog definitions (`src/include/catalog/pg_publication_namespace.h`), the relation is registered with catalog OID `6237` (`PublicationNamespaceRelationId`) and primary key unique B-tree index `pg_publication_namespace_oid_index` (OID `6238`, `PublicationNamespaceObjectIndexId`) on `(oid)`.

| Column    | Type  | References           | Description                                      |
| --------- | ----- | -------------------- | ------------------------------------------------ |
| `oid`     | `oid` | --                   | Row identifier (primary key)                     |
| `pnpubid` | `oid` | `pg_publication.oid` | Reference to the logical replication publication |
| `pnnspid` | `oid` | `pg_namespace.oid`   | Reference to the published database schema       |

## 3. Operational and Query Takeaways

- **Distinct from `puballtables`**: Publications with `pg_publication.puballtables = true` replicate all tables in the database automatically and do not require per-schema rows in `pg_publication_namespace`; conversely, schema-scoped publications record each included schema here.
- **Catalog Inspection**: Joining `pg_publication_namespace` with `pg_publication` and `pg_namespace` provides an exact audit of schema-scoped logical replication bindings before schema drops, renames, or subscription refreshes.
