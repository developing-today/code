# Track H Supplement (H79-H81): PostgreSQL Explicit Row Locking -- FOR UPDATE SKIP LOCKED & NOWAIT Queues

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (PostgreSQL, Storage Engines & Data Modeling) -- `H79`, `H80`, `H81`
- **Created**: 2026-12-12T13:16:00Z

## 1. Scope & Motivation

When multiple application workers claim jobs or inventory items concurrently
from a PostgreSQL table, plain `SELECT ... FOR UPDATE` forces competing
transactions to block on the same head row, serializing throughput and inviting
deadlocks. PostgreSQL's `FOR lock_strength [OF table_name] [NOWAIT | SKIP
LOCKED]` clauses let services build contention-free work queues (`SKIP LOCKED`)
or fail-fast resource reservations (`NOWAIT`) while minimizing foreign-key lock
interference (`FOR NO KEY UPDATE`).

## 2. Row Lock Strengths & Modifiers (`H79`)

| Clause / Option                   | Locking Behavior                                                                                                         | Intended Use Case                                                                             |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------- |
| **`FOR UPDATE`**                  | Strongest row lock; blocks other `FOR UPDATE`, `FOR NO KEY UPDATE`, `FOR SHARE`, `FOR KEY SHARE`, `UPDATE`, and `DELETE` | Row deletion or updates that modify primary/unique key columns                                |
| **`FOR NO KEY UPDATE`**           | Weaker than `FOR UPDATE`; allows concurrent `FOR KEY SHARE` (e.g., foreign-key reference checks on child tables)         | Default row lock for non-key column updates without blocking child inserts                    |
| **`FOR SHARE` / `FOR KEY SHARE`** | Shared row locks permitting concurrent readers while blocking conflicting updates/deletes                                | Preventing parent/reference rows from changing during multi-step checks                       |
| **`SKIP LOCKED`**                 | Silently skips any candidate row whose row-level lock cannot be acquired immediately                                     | Concurrent multi-worker job queues (`SELECT ... ORDER BY id LIMIT N FOR UPDATE SKIP LOCKED`)  |
| **`NOWAIT`**                      | Immediately raises an error (`55P03` lock_not_available) instead of blocking if a row is locked                          | Interactive reservations or API mutations that must fail fast rather than pile up connections |

Key PostgreSQL scoping rules (`SELECT` locking clause):

- **Table-Level `ROW SHARE` Lock Still Waits**: `NOWAIT` and `SKIP LOCKED`
  apply **only** to row-level locks; PostgreSQL still acquires the standard
  table-level `ROW SHARE` lock (which can block behind an `ACCESS EXCLUSIVE`
  DDL lock unless `LOCK TABLE ... NOWAIT` is executed first).
- **`WITH` CTE Boundary**: A locking clause on the outer query does **not**
  propagate into `WITH` CTEs; place `FOR UPDATE SKIP LOCKED` directly inside
  the CTE when using `WITH claimed AS (SELECT ... FOR UPDATE SKIP LOCKED)
UPDATE ...`.
- **Multi-Table `OF table_name`**: Omitting `OF` locks rows from every table in
  the `FROM` clause; specify `OF jobs` on joins so read-only lookup tables are
  not needlessly locked.

Primary references:

- PostgreSQL Official Documentation -- `SELECT` (The Locking Clause: `FOR UPDATE`, `FOR NO KEY UPDATE`, `NOWAIT`, `SKIP LOCKED`): https://www.postgresql.org/docs/current/sql-select.html

## 3. Common Concurrency Pitfalls (`H80`)

- **Using `SKIP LOCKED` for Financial Totals or General Reporting**: Because
  `SKIP LOCKED` deliberately omits locked rows, it returns an inconsistent view
  of table state and must never be used for aggregations or balance checks.
- **Holding `FOR UPDATE SKIP LOCKED` Transactions Open Across External I/O**:
  Executing HTTP calls or long jobs while keeping the claiming transaction open
  pins MVCC snapshots and blocks `VACUUM`. Claim rows in a short transaction
  (updating `status = 'in_progress'`, `lease_until = ...`), commit, then process.
- **Unnecessary `FOR UPDATE` Blocking Foreign-Key Inserts**: Using `FOR UPDATE`
  when only non-key columns change blocks concurrent `FOR KEY SHARE` checks on
  referencing child tables; use `FOR NO KEY UPDATE` instead.

## 4. Queue & Row-Locking Guidelines for ID (`H81`)

1. **Use Short Claim-and-Commit Transactions With `FOR UPDATE SKIP LOCKED`**:
   Pair `WITH next_job AS (SELECT id FROM jobs WHERE ... ORDER BY ... LIMIT 1
FOR UPDATE SKIP LOCKED) UPDATE jobs SET status = 'running' ...` with a
   lease timeout for crash recovery.
2. **Scope Multi-Table Locks With `OF <alias>` and Prefer `FOR NO KEY UPDATE`**:
   Lock only the mutated target table and avoid blocking child foreign-key
   inserts when key columns are untouched.
3. **Use `NOWAIT` + `lock_timeout` on Latency-Sensitive Paths**: Prevent lock
   queues from exhausting connection pools during hot-row contention or DDL.
