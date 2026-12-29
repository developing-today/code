# Research Supplement: PostgreSQL `pg_opclass` System Catalog

- **Batch**: `21513-b540` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H715-H717`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - PostgreSQL Documentation, _`pg_opclass`_: <https://www.postgresql.org/docs/current/catalog-pg-opclass.html>
  - PostgreSQL Documentation, _Operator Classes and Operator Families_: <https://www.postgresql.org/docs/current/indexes-opclass.html>

## 1. Purpose and Role in the Indexing Architecture

`pg_opclass` defines index access method **operator classes** in PostgreSQL. Each row binds a specific index access method (`pg_am`) and an indexed column data type (`opcintype`) to an operator family (`pg_opfamily`), specifying the default or named operator semantics used when building and querying an index on that column. An operator class is a subset of an operator family (`pg_opfamily`); the operators usable for a column are those in the family whose left-hand input matches the column's data type.

## 2. Schema and Column Reference

| Column         | Type   | References         | Meaning                                                                                           |
| -------------- | ------ | ------------------ | ------------------------------------------------------------------------------------------------- |
| `oid`          | `oid`  | --                 | Row identifier.                                                                                   |
| `opcmethod`    | `oid`  | `pg_am.oid`        | Index access method the operator class belongs to (e.g., `btree`, `hash`, `gist`, `gin`, `brin`). |
| `opcname`      | `name` | --                 | Name of the operator class within its namespace.                                                  |
| `opcnamespace` | `oid`  | `pg_namespace.oid` | Schema namespace containing the operator class.                                                   |
| `opcowner`     | `oid`  | `pg_authid.oid`    | Owner role of the operator class.                                                                 |
| `opcfamily`    | `oid`  | `pg_opfamily.oid`  | Containing operator family.                                                                       |
| `opcintype`    | `oid`  | `pg_type.oid`      | Data type of the table column indexed by this operator class.                                     |
| `opcdefault`   | `bool` | --                 | `true` if this operator class is the default for `(opcmethod, opcintype)`.                        |
| `opckeytype`   | `oid`  | `pg_type.oid`      | Type of key data stored inside the index, or `0` when identical to `opcintype`.                   |

## 3. Structural Invariants

1. **Access-method alignment**: Every row's `opcmethod` MUST match `pg_opfamily.opfmethod` for its referenced `opcfamily`.
2. **Unique default per `(opcmethod, opcintype)`**: At most one `pg_opclass` row may have `opcdefault = true` for any given `(opcmethod, opcintype)` pair; `CREATE INDEX` selects this row automatically when no explicit opclass is named.
3. **Index key storage decoupling (`opckeytype`)**: Access methods such as GiST, GIN, or SP-GiST frequently store a compressed, bounding-box, or element-extracted key representation distinct from the heap column type; `opckeytype != 0` records that internal index storage type.

## 4. Operational Diagnostics and Inspection

Inspect available operator classes and defaults across access methods:

```sql
SELECT am.amname AS index_method,
       opc.opcname AS opclass_name,
       opc.opcintype::regtype AS indexed_type,
       opc.opcdefault AS is_default,
       NULLIF(opc.opckeytype, 0)::regtype AS stored_key_type
FROM pg_am am
JOIN pg_opclass opc ON opc.opcmethod = am.oid
ORDER BY index_method, opclass_name;
```

### Practical Takeaways

- Non-default operator classes (such as `text_pattern_ops` / `varchar_pattern_ops` under non-C collations, or `jsonb_path_ops` for GIN containment) can be paired on the same column alongside a default index to support distinct query predicates.
- When debugging why the planner ignores a `LIKE 'prefix%'` index scan, check `pg_opclass` alongside the column's collation to verify whether a `*_pattern_ops` class or `C` collation is required.

## 5. Primary References

- PostgreSQL Documentation, _System Catalogs -- `pg_opclass`_: <https://www.postgresql.org/docs/current/catalog-pg-opclass.html>
- PostgreSQL Documentation, _Operator Classes and Operator Families_: <https://www.postgresql.org/docs/current/indexes-opclass.html>
