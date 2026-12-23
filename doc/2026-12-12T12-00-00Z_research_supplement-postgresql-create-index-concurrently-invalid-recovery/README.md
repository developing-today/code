# Track H Supplement (H76-H78): PostgreSQL CREATE INDEX CONCURRENTLY -- Two-Scan Waits & INVALID Index Recovery

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Databases, Storage Engines, SQL & Indexing) -- `H76`, `H77`, `H78`
- **Created**: 2026-12-12T12:00:00Z

## 1. Scope & Motivation

A standard `CREATE INDEX` in PostgreSQL takes a `SHARE` lock on the target
table, blocking all `INSERT`, `UPDATE`, and `DELETE` traffic for the entire
build duration -- causing immediate production outages on large tables.
`CREATE INDEX CONCURRENTLY` avoids blocking concurrent writes by performing two
table scans with snapshot waits, but introduces distinct operational hazards
(non-transactional execution, long-transaction stalls, and leftover `INVALID`
indexes) that migration pipelines must handle explicitly.

## 2. Execution Phases & Behavioral Differences (`H76`)

| Aspect                  | Standard `CREATE INDEX`                   | `CREATE INDEX CONCURRENTLY`                                                                                                                                 |
| ----------------------- | ----------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Write Locking**       | Acquires `SHARE` lock (blocks all writes) | Allows concurrent `INSERT`/`UPDATE`/`DELETE` throughout the build                                                                                           |
| **Transaction Blocks**  | Allowed inside `BEGIN ... COMMIT`         | **Forbidden** inside a transaction block (must run outside `BEGIN`/`COMMIT`)                                                                                |
| **Table Scans & Waits** | Single table scan                         | Two table scans plus waits for transactions holding snapshots predating each scan to terminate                                                              |
| **Failure Mode**        | Clean rollback; no leftover index         | Leaves an **`INVALID`** index behind (ignored by queries, but still incurs write-update overhead)                                                           |
| **Unique Index Caveat** | Enforced atomically at commit             | Uniqueness constraint starts enforcing at the **second scan** -- and an `INVALID` unique index left by a second-scan failure continues enforcing uniqueness |

Primary references:

- PostgreSQL Official Documentation -- `CREATE INDEX` (`CONCURRENTLY`, Two-Scan Waits, `INVALID` Indexes): https://www.postgresql.org/docs/current/sql-createindex.html

## 3. Production Migration Pitfalls (`H77`)

- **Silent `INVALID` Index Accumulation**: If `CREATE INDEX CONCURRENTLY` fails
  (due to a deadlock, statement timeout, or uniqueness violation), the
  migration fails while leaving an `INVALID` index that slows every `INSERT`
  and `UPDATE` without serving any queries. Recover by running
  `DROP INDEX CONCURRENTLY` + retry, or `REINDEX INDEX CONCURRENTLY`.
- **Stalled Builds Behind Long-Running Queries or Other Concurrent Builds**:
  After the second scan, the build waits for all older snapshots to finish --
  including long analytical queries, `idle in transaction` sessions, or
  concurrent partial/expression index builds on other tables.
- **Migration Frameworks Wrapping DDL in Transactions**: Many migration runners
  auto-wrap SQL files in `BEGIN ... COMMIT`, causing `CREATE INDEX CONCURRENTLY`
  to fail immediately unless marked non-transactional.

## 4. Online Indexing Guidelines for ID (`H78`)

1. **Mandate `CREATE INDEX CONCURRENTLY` (and `DROP INDEX CONCURRENTLY`) on All
   Live Production Tables**: Configure migration runners to execute index DDL
   outside transaction blocks.
2. **Verify `pg_index.indisvalid = true` After Every Concurrent Index
   Migration**: Fail deployment pipelines and clean up via `DROP INDEX
CONCURRENTLY` or `REINDEX INDEX CONCURRENTLY` whenever an `INVALID` index
   appears.
3. **Never Run Concurrent Index Builds While Long Snapshots Are Active**: Check
   `pg_stat_activity` for long-running queries or `idle in transaction`
   sessions before starting builds on hot tables.
