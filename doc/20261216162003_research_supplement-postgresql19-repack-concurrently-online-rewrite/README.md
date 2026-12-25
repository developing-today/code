# PostgreSQL 19 `REPACK (CONCURRENTLY)`: Online Table Rewriting and Index Clustering

- **Batch**: `21513-b258` (`Track H`, cells `H340`-`H342`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Overview and Role in PostgreSQL 19

PostgreSQL 19 introduces the core **`REPACK`** SQL command to reclaim dead-tuple disk space and physically reorganize table contents to improve query locality and I/O efficiency. Critically, **`REPACK (CONCURRENTLY)`** performs this reorganization **without blocking concurrent reads and writes** on the target table -- bringing online table-repacking capabilities directly into core PostgreSQL without requiring external trigger-based extensions.

## 2. Syntax and Options

```sql
REPACK [ ( option [, ...] ) ]
    [ table_and_columns [ USING INDEX [ index_name ] ] ]

REPACK [ ( option [, ...] ) ]
    USING INDEX
```

Where `option` is any combination of:

| Option                       | Behavior and Constraints                                                                                                                                                                                                                                             |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `CONCURRENTLY [ boolean ]`   | Allows other transactions to continue reading and writing the table during repacking instead of holding an `ACCESS EXCLUSIVE` lock for the full rewrite. Cannot be used with the database-wide (no table specified) form, and cannot run inside a transaction block. |
| `VERBOSE [ boolean ]`        | Emits progress reports at `INFO` level as each table is repacked.                                                                                                                                                                                                    |
| `ANALYZE [ boolean ]`        | Runs `ANALYZE` on the table immediately after repacking to refresh planner statistics. Currently supported only when a single non-partitioned table is specified; cannot be executed inside a transaction block, function, procedure, or `DO` block.                 |
| `USING INDEX [ index_name ]` | Physically reorders table rows according to the specified index (clustering order) during the repack pass.                                                                                                                                                           |

## 3. Locking and Execution Constraints

1. **Default vs. Concurrent Locking**: Without `CONCURRENTLY`, `REPACK` acquires an **`ACCESS EXCLUSIVE`** lock on the target table, blocking all concurrent queries and DML. With `CONCURRENTLY`, concurrent reads and writes continue during the main rewrite phase.
2. **Transaction-Block Restrictions**: Both the multi-table/database-wide form and `ANALYZE` / `CONCURRENTLY` forms cannot execute inside an explicit transaction block (`BEGIN ... COMMIT`), function, procedure, or `DO` block -- run them as top-level autocommit statements in maintenance scripts.
3. **Partitioned Tables**: When using `ANALYZE`, target individual leaf partitions rather than a partitioned parent table (or run `ANALYZE` as a separate step after repacking).

## 4. Operational Maintenance Pattern

```sql
-- Online bloat reclamation with index ordering, progress output, and fresh stats
REPACK (CONCURRENTLY, VERBOSE, ANALYZE) orders USING INDEX orders_created_at_idx;
```

Operators should verify adequate free disk headroom (comparable to the table plus its indexes) before starting an online repack and monitor I/O and WAL generation during peak traffic windows.

## 5. Primary References

- PostgreSQL 19 Documentation -- `REPACK`: https://www.postgresql.org/docs/current/sql-repack.html
- PostgreSQL 19 Release Notes (Appendix E.1): https://www.postgresql.org/docs/current/release-19.html
