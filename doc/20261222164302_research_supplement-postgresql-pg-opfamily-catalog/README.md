# Research Supplement: PostgreSQL `pg_opfamily` System Catalog

- **Batch**: `21513-b544` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H721-H723`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - PostgreSQL Documentation, _System Catalogs: `pg_opfamily`_: <https://www.postgresql.org/docs/current/catalog-pg-opfamily.html>
  - PostgreSQL Documentation, _11.10. Operator Classes and Operator Families_: <https://www.postgresql.org/docs/current/indexes-opclass.html>

## 1. Purpose of Operator Families

In PostgreSQL, an **operator class** (`pg_opclass`) defines the minimal set of operators and support routines required for an index access method (such as `btree`, `hash`, `gist`, or `gin`) to index a single data type. An **operator family** (`pg_opfamily`) groups one or more related operator classes together with **cross-data-type operators** and support functions that share compatible access-method semantics (for example, comparing `int2`, `int4`, and `int8` within `integer_ops`).

This grouping lets the query planner use an index on an `int4` column to satisfy a predicate against an `int8` constant, and reason about equivalence classes and sort orders across compatible types.

## 2. Schema and Catalog Columns

| Column         | Type   | Reference          | Description                                         |
| -------------- | ------ | ------------------ | --------------------------------------------------- |
| `oid`          | `oid`  | --                 | Row identifier                                      |
| `opfmethod`    | `oid`  | `pg_am.oid`        | Index access method this operator family belongs to |
| `opfname`      | `name` | --                 | Name of the operator family                         |
| `opfnamespace` | `oid`  | `pg_namespace.oid` | Schema namespace containing the operator family     |
| `opfowner`     | `oid`  | `pg_authid.oid`    | Owner role of the operator family                   |

## 3. Distribution Across Companion Catalogs

A `pg_opfamily` row is intentionally lightweight: the majority of an operator family's semantic definition lives in three companion catalogs that reference `pg_opfamily.oid`:

1. **`pg_opclass`**: Individual operator classes belonging to the family (`opcfamily`).
2. **`pg_amop`**: Search and ordering operators associated with the family (`amopfamily`).
3. **`pg_amproc`**: Access-method support procedures (for example, B-tree comparison or hash functions) associated with the family (`amprocfamily`).

## 4. Introspection Query Pattern

```sql
SELECT am.amname AS index_method,
       opf.opfname AS opfamily_name,
       amop.amopopr::regoperator AS opfamily_operator
FROM pg_am am
JOIN pg_opfamily opf ON opf.opfmethod = am.oid
JOIN pg_amop amop ON amop.amopfamily = opf.oid
ORDER BY index_method, opfamily_name, opfamily_operator::text;
```
