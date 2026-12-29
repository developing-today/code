# PostgreSQL System Catalog: `pg_rewrite`

- **Batch / Cell**: `21513-b628` / Track H (`H829-H831`)
- **Primary Source**: [PostgreSQL Documentation -- `pg_rewrite`](https://www.postgresql.org/docs/current/catalog-pg-rewrite.html)
- **Catalog Role**: Stores query rewrite rules for tables and views (including the `_RETURN` `ON SELECT` rule that implements every SQL view in PostgreSQL)
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Schema and Column Reference

Every row in `pg_rewrite` represents a rewrite rule attached to a relation in `pg_class`:

| Column       | Type           | Semantics                                                                                                                 |
| ------------ | -------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `oid`        | `oid`          | Row identifier                                                                                                            |
| `rulename`   | `name`         | Rule name (unique per relation; views use `_RETURN`)                                                                      |
| `ev_class`   | `oid`          | References `pg_class.oid` -- the table or view this rule applies to                                                       |
| `ev_type`    | `char`         | Event type: `'1'` = `SELECT`, `'2'` = `UPDATE`, `'3'` = `INSERT`, `'4'` = `DELETE`                                        |
| `ev_enabled` | `char`         | Controls firing under `session_replication_role`: `'O'` (origin/local), `'D'` (disabled), `'R'` (replica), `'A'` (always) |
| `is_instead` | `bool`         | `true` if the rule is an `INSTEAD` rule (replaces the original query); `false` for `ALSO` rules                           |
| `ev_qual`    | `pg_node_tree` | Serialized expression tree (`nodeToString()`) for the rule's `WHERE` qualifying condition                                 |
| `ev_action`  | `pg_node_tree` | Serialized query tree (`nodeToString()`) for the rule's rewrite action(s)                                                 |

## 2. Key Invariants and Replication Semantics

1. **`pg_class.relhasrules` Coupling**: PostgreSQL requires `pg_class.relhasrules` to be `true` whenever a relation has any rows in `pg_rewrite`. The query rewriter checks this flag as a fast path before loading rewrite rules.
2. **Replication Role Filtering (`ev_enabled`)**: Just like triggers in `pg_trigger`, `ev_enabled` governs whether a rewrite rule executes during logical replication or `session_replication_role = 'replica'` sessions (`'O'` skips in replica mode, `'R'` fires only in replica mode, `'A'` fires unconditionally, `'D'` never fires).
3. **Human-Readable Inspection**: Because `ev_qual` and `ev_action` store internal `pg_node_tree` representations, operators should use `pg_get_ruledef(oid)` or the `pg_rules` system view rather than parsing raw `pg_node_tree` text.

## 3. Operational Audit Queries

```sql
SELECT r.ev_class::regclass AS relation,
       r.rulename,
       r.ev_type,
       r.ev_enabled,
       r.is_instead,
       pg_get_ruledef(r.oid, true) AS definition
FROM pg_rewrite r
WHERE r.rulename <> '_RETURN'
ORDER BY relation, r.rulename;
```

## 4. References

- [PostgreSQL Documentation -- `pg_rewrite`](https://www.postgresql.org/docs/current/catalog-pg-rewrite.html)
