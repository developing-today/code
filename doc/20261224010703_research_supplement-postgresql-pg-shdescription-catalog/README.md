# Research Supplement: PostgreSQL `pg_shdescription` System Catalog

- **Batch**: `21513-b609` (`Track H`, cells `H805-H807`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - PostgreSQL Documentation: `pg_shdescription` -- https://www.postgresql.org/docs/current/catalog-pg-shdescription.html
  - pgPedia: `pg_shdescription` -- https://pgpedia.info/p/pg_shdescription.html
  - pgPedia: `shobj_description()` -- https://pgpedia.info/s/shobj_description.html

## 1. Purpose and Cluster-Wide Scope

`pg_catalog.pg_shdescription` (introduced in PostgreSQL 8.2) stores optional text comments attached to cluster-shared database objects -- specifically databases (`pg_database`), roles (`pg_authid`), and tablespaces (`pg_tablespace`). Unlike per-database `pg_description`, there is only one physical `pg_shdescription` catalog shared across all databases in a PostgreSQL cluster.

## 2. Schema and Indexing

`pg_catalog.pg_shdescription` has three non-null columns and a composite primary key (`pg_shdescription_o_c_index`, btree on `(objoid, classoid)`):

- `objoid` (`oid`, `NOT NULL`): OID of the shared object the comment describes.
- `classoid` (`oid`, `NOT NULL`): OID in `pg_class` of the shared system catalog containing that object.
- `description` (`text`, collation `C`, `NOT NULL` since PostgreSQL 9.5): arbitrary text description.

Unlike `pg_description`, `pg_shdescription` has no `objsubid` column because cluster-shared objects do not have sub-objects such as table columns.

## 3. SQL Interface and Security Considerations

- **Mutation**: Comments are created or replaced via `COMMENT ON DATABASE|ROLE|TABLESPACE <name> IS '<text>'` and removed by setting `IS NULL` (deleting the row). Dropping a shared object automatically removes its entry.
- **Querying**: Built-in `pg_catalog.shobj_description(object_oid, catalog_name)` returns `text` or `NULL` without joining `pg_shdescription` directly, and powers `psql` meta-commands such as `\l+`, `\du+`, and `\db+`.
- **Visibility Boundary**: Because `pg_shdescription` is globally readable across every database in the cluster, any user able to connect to any database can read comments on all shared objects; secrets or sensitive operational metadata must never be stored in shared-object comments.
