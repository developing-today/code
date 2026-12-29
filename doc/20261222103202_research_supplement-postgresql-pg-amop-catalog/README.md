# PostgreSQL `pg_amop` -- Access Method Operators System Catalog

- **Batch**: `21513-b535` (`offset-producer-seat`, Track H, cells `H709-H711`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation -- System Catalogs (`pg_amop`), `https://www.postgresql.org/docs/current/catalog-pg-amop.html`

## 1. Overview and Role in Query Planning

`pg_amop` is the PostgreSQL system catalog that maps **operators** (rows in `pg_operator`) to **index access method operator families** (`pg_opfamily`). Whenever the PostgreSQL query planner evaluates whether a `WHERE` predicate (such as `col >= 42`, `jsonb_col @> '{"a":1}'`, or `geom <-> point`) or an `ORDER BY` clause can be satisfied by a B-tree, Hash, GiST, SP-GiST, GIN, or BRIN index, it consults `pg_amop`.

If an operator is absent from the index's operator family in `pg_amop` for the predicate's left/right operand types, the planner **cannot** use that index for the predicate (even if a semantically equivalent cast exists).

## 2. Catalog Schema and Column Semantics

| Column           | Type   | Semantics                                                                                                                                                                     |
| ---------------- | ------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `oid`            | `oid`  | Row identifier.                                                                                                                                                               |
| `amopfamily`     | `oid`  | Reference to `pg_opfamily.oid` (the operator family containing this entry).                                                                                                   |
| `amoplefttype`   | `oid`  | Left-hand operand data type (`pg_type.oid`).                                                                                                                                  |
| `amoprighttype`  | `oid`  | Right-hand operand data type (`pg_type.oid`).                                                                                                                                 |
| `amopstrategy`   | `int2` | Access-method-specific strategy number (for B-tree: `1`=`<`, `2`=`<=`, `3`=`=`, `4`=`>=`, `5`=`>`).                                                                           |
| `amoppurpose`    | `char` | `'s'` for **search** operators (`WHERE` qualification) or `'o'` for **ordering** operators (kNN `ORDER BY col <-> const` in GiST/SP-GiST).                                    |
| `amopopr`        | `oid`  | Reference to `pg_operator.oid`.                                                                                                                                               |
| `amopmethod`     | `oid`  | Reference to `pg_am.oid` (denormalized copy of `pg_opfamily.opfmethod` for fast lookup).                                                                                      |
| `amopsortfamily` | `oid`  | For ordering operators (`amoppurpose = 'o'`), the B-tree operator family (`pg_opfamily.oid`) defining the sort order of the operator's result type; `0` for search operators. |

## 3. Diagnostic Queries

### 3.1 Inspect All Operators Supported by a Given Index Access Method & Operator Family

```sql
SELECT
    am.amname,
    opf.opfname,
    amop.amopstrategy,
    amop.amoppurpose,
    amop.amoplefttype::regtype  AS left_type,
    opr.oprname                 AS op,
    amop.amoprighttype::regtype AS right_type
FROM pg_amop AS amop
JOIN pg_am AS am        ON am.oid = amop.amopmethod
JOIN pg_opfamily AS opf ON opf.oid = amop.amopfamily
JOIN pg_operator AS opr ON opr.oid = amop.amopopr
WHERE am.amname = 'btree'
  AND opf.opfname = 'integer_ops'
ORDER BY amop.amoplefttype, amop.amoprighttype, amop.amopstrategy;
```

### 3.2 Find All kNN Ordering Operators (`amoppurpose = 'o'`)

```sql
SELECT
    am.amname,
    opf.opfname,
    amop.amoplefttype::regtype  AS left_type,
    opr.oprname                 AS op,
    amop.amoprighttype::regtype AS right_type,
    sort_opf.opfname            AS sort_family
FROM pg_amop AS amop
JOIN pg_am AS am             ON am.oid = amop.amopmethod
JOIN pg_opfamily AS opf      ON opf.oid = amop.amopfamily
JOIN pg_operator AS opr      ON opr.oid = amop.amopopr
LEFT JOIN pg_opfamily AS sort_opf ON sort_opf.oid = amop.amopsortfamily
WHERE amop.amoppurpose = 'o'
ORDER BY am.amname, opf.opfname;
```

## 4. Practical Debugging Value

- **Diagnosing Ignored Indexes**: When `EXPLAIN` falls back to a `Seq Scan` on a custom type, `citext`, `jsonb`, or `pg_trgm` column, querying `pg_amop` for the index's `opclass`/`opfamily` immediately reveals whether the SQL operator is registered for that `(left_type, right_type)` pair (for example, `varchar_pattern_ops` vs. default `text_ops` for `LIKE 'prefix%'`).
- **Cross-Type Comparisons**: `integer_ops` registers cross-type operators across `int2`, `int4`, and `int8`, allowing an `int8` index to be used for `WHERE bigint_col = 42` without casting, whereas types outside the family cannot share index scans.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify PostgreSQL documentation URL (`https://www.postgresql.org/docs/current/catalog-pg-amop.html`), and confirm column names and `amoppurpose` (`'s'`/`'o'`) values.
