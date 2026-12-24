# PostgreSQL System Catalog: `pg_statistic_ext`

- **Batch / Cell**: `21513-b630` / Track H (`H832-H834`)
- **Primary Source**: [PostgreSQL Documentation -- `pg_statistic_ext`](https://www.postgresql.org/docs/current/catalog-pg-statistic-ext.html)
- **Catalog Role**: Stores metadata definitions of extended multivariate and expression planner statistics objects created via `CREATE STATISTICS`
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Schema and Column Reference

Each row in `pg_statistic_ext` defines one extended statistics object attached to a table in `pg_class`:

| Column          | Type           | Semantics                                                                                                                                |
| --------------- | -------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `oid`           | `oid`          | Row identifier                                                                                                                           |
| `stxrelid`      | `oid`          | References `pg_class.oid` -- table whose columns/expressions are described                                                               |
| `stxname`       | `name`         | Name of the statistics object                                                                                                            |
| `stxnamespace`  | `oid`          | References `pg_namespace.oid` -- schema containing the statistics object                                                                 |
| `stxowner`      | `oid`          | References `pg_authid.oid` -- owner of the statistics object                                                                             |
| `stxkeys`       | `int2vector`   | Attribute numbers (`pg_attribute.attnum`) of covered table columns (e.g., `1 3`)                                                         |
| `stxstattarget` | `int2`         | Target sample size (`0` = collect none; `NULL` = max of referenced column targets or system default; `> 0` = explicit MCV/sample target) |
| `stxkind`       | `char[]`       | Array of statistics kinds enabled (`d` = n-distinct, `f` = functional dependencies, `m` = MCV list, `e` = expressions)                   |
| `stxexprs`      | `pg_node_tree` | Serialized expression trees (`nodeToString()`) for non-column expression attributes (`NULL` if only simple columns)                      |

## 2. Separation Between Definition and Computed Data

`CREATE STATISTICS` immediately inserts the complete definition row into `pg_statistic_ext`, **without** computing any statistical samples. Subsequent `ANALYZE` runs compute the requested multivariate/expression statistics and store the actual payloads in the companion catalog **`pg_statistic_ext_data`** (exposed safely via the `pg_stats_ext` and `pg_stats_ext_exprs` views, which enforce column-level privileges).

## 3. Operational Audit Query

```sql
SELECT s.stxrelid::regclass AS table_name,
       s.stxname,
       s.stxkeys,
       s.stxkind,
       s.stxstattarget,
       (d.stxoid IS NOT NULL) AS has_analyzed_data
FROM pg_statistic_ext s
LEFT JOIN pg_statistic_ext_data d ON d.stxoid = s.oid
ORDER BY table_name, s.stxname;
```

## 4. References

- [PostgreSQL Documentation -- `pg_statistic_ext`](https://www.postgresql.org/docs/current/catalog-pg-statistic-ext.html)
