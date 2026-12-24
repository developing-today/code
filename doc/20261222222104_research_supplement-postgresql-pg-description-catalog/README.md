# Research Supplement: PostgreSQL `pg_catalog.pg_description` System Catalog

- Batch: `21513-b555` (Track H, items `H736-H738`)
- Tracking: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source:
  - PostgreSQL Current Documentation, Section 52.19 (`pg_description`): `https://www.postgresql.org/docs/current/catalog-pg-description.html`

## 1. Purpose and Scope

`pg_catalog.pg_description` stores optional human-readable descriptions (comments) attached to database-local PostgreSQL objects via the SQL `COMMENT ON ... IS '...'` command. These descriptions are surfaced by client inspection tools such as `psql`'s `\d` family of meta-commands and by schema introspection queries.

`pg_description` is strictly per-database: descriptions of cluster-wide shared objects (such as databases, roles, and tablespaces) are stored separately in `pg_catalog.pg_shdescription`.

## 2. Schema Definition

| Column        | Type   | Reference / Semantics                                                                                                                                              |
| ------------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `objoid`      | `oid`  | OID of the described object (references any OID-bearing system catalog)                                                                                            |
| `classoid`    | `oid`  | OID of the system catalog in which the object appears (references `pg_class.oid`)                                                                                  |
| `objsubid`    | `int4` | For a comment on a table column, the column number (`attnum`, referencing `pg_attribute.attnum` together with `objoid`/`classoid`); `0` for all other object types |
| `description` | `text` | Arbitrary text serving as the description of the object                                                                                                            |

## 3. Lookup Mechanics and Helper Functions

Because `(objoid, classoid, objsubid)` forms the composite logical key across heterogeneous catalogs:

- **Table or Relation Comment**: `classoid = 'pg_catalog.pg_class'::regclass`, `objoid = rel.oid`, `objsubid = 0`.
- **Column Comment**: `classoid = 'pg_catalog.pg_class'::regclass`, `objoid = rel.oid`, `objsubid = att.attnum` (`> 0`).
- **Function, Type, Schema, or Trigger Comment**: `classoid` matches the owning catalog (`pg_proc`, `pg_type`, `pg_namespace`, `pg_trigger`, etc.) and `objsubid = 0`.
- **Built-in Accessors**: PostgreSQL provides `obj_description(object_oid, catalog_name)` and `col_description(table_oid, column_number)` to query `pg_description` cleanly without hand-joining `pg_class` for `classoid` resolution.

## 4. Operational and Lifecycle Characteristics

- **Automatic Cleanup**: Dropping a database object (or dropping a table column) automatically removes its corresponding rows from `pg_description` via PostgreSQL's internal dependency/comment cleanup paths.
- **Overwrite and Removal**: Executing `COMMENT ON <object> IS NULL` deletes the matching row from `pg_description` rather than storing a SQL `NULL` in `description`.
- **Backup and Migration Fidelity**: `pg_dump` emits `COMMENT ON` statements derived from `pg_description`, making schema comments durable across logical dumps and schema-diff pipelines.

## 5. Engineering Relevance for `developing-today/code`

- **Schema Documentation and Code Generation**: Migration and ORM/codegen tooling can treat `COMMENT ON TABLE` / `COMMENT ON COLUMN` as structured metadata (e.g., PII classification tags or ownership annotations) read deterministically from `pg_description` via `(objoid, classoid, objsubid)`.
- **Avoiding Cross-Catalog OID Collisions**: Always filter on both `classoid` and `objsubid` when joining `pg_description` directly; joining on `objoid` alone risks colliding OIDs across distinct system catalogs.
