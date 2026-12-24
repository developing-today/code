# Research Supplement: PostgreSQL System Catalog -- `pg_attrdef`

- **Batch / Cells**: `21513-b639` (Track H: `H844-H846`)
- **Primary Source**: PostgreSQL Documentation, _System Catalogs: `pg_attrdef`_ -- https://www.postgresql.org/docs/current/catalog-pg-attrdef.html
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Role and Sparse-Row Semantics

The database-specific catalog `pg_attrdef` stores **column default expressions** (`DEFAULT ...`) and **generation expressions** (`GENERATED ALWAYS AS (...) STORED` / `VIRTUAL`). Core column metadata resides in `pg_attribute`; `pg_attrdef` is sparse and contains rows **only** for columns that have an explicitly declared default or generation expression (corresponding to `pg_attribute.atthasdef = true`).

## 2. Column Schema

| Column    | Type           | Semantics                                                                                                                                           |
| :-------- | :------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------- |
| `oid`     | `oid`          | Row identifier (referenced by `pg_depend` for dependency tracking of functions, sequences, or types used inside the default/generation expression). |
| `adrelid` | `oid`          | Owning table or relation (`pg_class.oid`).                                                                                                          |
| `adnum`   | `int2`         | Column number (`pg_attribute.attnum`) within `adrelid`.                                                                                             |
| `adbin`   | `pg_node_tree` | Internal `nodeToString()` parse-tree representation of the default or generation expression.                                                        |

## 3. Decompiling Expressions Safely

Because `adbin` stores a binary/serialized `pg_node_tree` (not raw SQL text), schema inspection tools MUST decompile it using the built-in system function:

```sql
SELECT
    a.attname,
    a.attgenerated,
    pg_get_expr(d.adbin, d.adrelid) AS expr_sql
FROM pg_attribute AS a
JOIN pg_attrdef AS d
  ON d.adrelid = a.attrelid
 AND d.adnum = a.attnum
WHERE a.attrelid = 'public.my_table'::regclass
  AND a.attnum > 0
  AND NOT a.attisdropped;
```

- Always distinguish defaults (`a.attgenerated = ''`) from generated columns (`a.attgenerated <> ''`), since both populate `pg_attrdef`.
- Never parse `adbin` strings directly; `nodeToString()` layout can change across major PostgreSQL releases, whereas `pg_get_expr(adbin, adrelid)` provides version-stable SQL output (and reflects renamed objects referenced by OID).

## 4. Operational and Migration Notes

- **Sequence ownership & dependencies**: `SERIAL` / `nextval(...)` defaults create `pg_depend` links from the `pg_attrdef` OID to the underlying sequence; dropping a default (`ALTER TABLE ... ALTER COLUMN ... DROP DEFAULT`) removes the `pg_attrdef` row and releases that dependency.
- **Schema diffing**: Join `pg_attribute` with `LEFT JOIN pg_attrdef` filtering `NOT attisdropped` to avoid phantom diffs from dropped columns.
