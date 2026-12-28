# Track H Supplement (H100-H102): PostgreSQL MERGE Statement, RETURNING with merge_action() & Concurrency vs ON CONFLICT

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Databases, Storage Engines & Query Execution) -- `H100`, `H101`, `H102`
- **Created**: 2026-12-12T20:42:00Z

## 1. Scope & Motivation

SQL `MERGE` synchronizes a target table against a source relation or staging
batch in a single statement by conditionally executing `INSERT`, `UPDATE`,
`DELETE`, or `DO NOTHING`. Unlike PostgreSQL's `INSERT ... ON CONFLICT`,
`MERGE` handles multi-branch reconciliation (including deleting target rows
absent from the source) and supports full `RETURNING` introspection, but its
concurrency guarantees differ sharply from `ON CONFLICT`.

## 2. Branch Evaluation & Trigger Execution Order (`H100`)

For each joined row between source and target, PostgreSQL classifies the row
into one of three states and tests `WHEN` clauses **in declared order**,
executing **at most one** matching action per candidate row:

| Clause                                             | Trigger Condition                                                                     | Allowed Actions                                                                             |
| -------------------------------------------------- | ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| **`WHEN MATCHED [AND condition]`**                 | Source row joins to a target row                                                      | `UPDATE`, `DELETE`, `DO NOTHING` (condition may reference both source and target columns)   |
| **`WHEN NOT MATCHED [BY TARGET] [AND condition]`** | Source row has no matching target row                                                 | `INSERT`, `DO NOTHING`                                                                      |
| **`WHEN NOT MATCHED BY SOURCE [AND condition]`**   | Target row has no matching source row (PostgreSQL extension beyond core SQL standard) | `UPDATE`, `DELETE`, `DO NOTHING` (subqueries can reference only original target row values) |

- **Per-Row Execution Pipeline**: Once the first `WHEN` condition evaluates to
  `true`, PostgreSQL runs:
  1. `BEFORE ROW` triggers matching that specific action's event type (`INSERT`, `UPDATE`, or `DELETE`).
  2. The action itself plus target table check constraints.
  3. `AFTER ROW` triggers for that action's event type.
- **Command Tag**: On completion, `MERGE` returns `MERGE <total_count>`, where
  `total_count` is the combined count of inserted, updated, and deleted rows.

## 3. `RETURNING`, `merge_action()` & `OLD`/`NEW` Row Access (`H101`)

PostgreSQL extends SQL `MERGE` with a `RETURNING` clause that emits one output
row per changed row (inserted, updated, or deleted):

- **`merge_action()`**: Returns the exact action executed for each returned row
  (`'INSERT'`, `'UPDATE'`, or `'DELETE'`), eliminating guesswork in audit logs
  or downstream CDC consumers.
- **`OLD` and `NEW` Row References**: By default, `OLD.<col>` / `OLD.*` return
  pre-change target values and `NEW.<col>` / `NEW.*` return post-change target
  values (customizable via `RETURNING WITH (OLD AS o, NEW AS n)`). An
  unqualified target column returns the new value for `INSERT`/`UPDATE` and the
  old value for `DELETE`:
  ```sql
  MERGE INTO wines w
  USING wine_stock_changes s ON s.winename = w.winename
  WHEN NOT MATCHED AND s.stock_delta > 0 THEN
    INSERT VALUES (s.winename, s.stock_delta)
  WHEN MATCHED AND w.stock + s.stock_delta > 0 THEN
    UPDATE SET stock = w.stock + s.stock_delta
  WHEN MATCHED THEN
    DELETE
  RETURNING merge_action(), w.winename, old.stock AS old_stock, new.stock AS new_stock;
  ```

## 4. `MERGE` vs `INSERT ... ON CONFLICT` Under Concurrency (`H102`)

- **Not Interchangeable**: PostgreSQL explicitly documents that `MERGE` and
  `INSERT ... ON CONFLICT` have different restrictions and are not
  interchangeable.
- **Concurrent Insert Races**: `INSERT ... ON CONFLICT` relies on speculative
  index insertion to atomically pivot an insert into an `UPDATE` (or `DO SELECT`)
  when another transaction inserts the same unique key concurrently. `MERGE`
  joins against a snapshot and does not provide speculative-insertion conflict
  pivoting -- concurrent transactions executing `MERGE` on the same new key can
  both see `NOT MATCHED`, attempt `INSERT`, and fail with a unique constraint
  violation unless serialized or retried by the caller.
- **Selection Rule**: Use `INSERT ... ON CONFLICT` for high-concurrency
  single-key upserts protected by a unique index; use `MERGE` for batch ETL
  reconciliation, conditional deletes (`WHEN NOT MATCHED BY SOURCE`), or
  multi-branch state transitions driven by a staging table.

## 5. Primary References

- PostgreSQL Documentation -- `MERGE` SQL Command Reference:
  https://www.postgresql.org/docs/current/sql-merge.html
  | Clause | Trigger Condition | Allowed Actions |
  | --- | --- | --- |
  | **`WHEN MATCHED [AND condition]`** | Source row joins to a target row | `UPDATE`, `DELETE`, `DO NOTHING` (condition may reference both source and target columns) |
  | **`WHEN NOT MATCHED [BY TARGET] [AND condition]`** | Source row has no matching target row | `INSERT`, `DO NOTHING` |
  | **`WHEN NOT MATCHED BY SOURCE [AND condition]`** | Target row has no matching source row (PostgreSQL extension beyond core SQL standard) | `UPDATE`, `DELETE`, `DO NOTHING` (subqueries can reference only original target row values) |
