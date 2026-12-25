# Track H Supplement (H109-H111): PostgreSQL B-Tree Deduplication & Bottom-Up Index Deletion

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Databases, Storage Engines, SQL & Transactions) -- `H109`, `H110`, `H111`
- **Created**: 2026-12-13T00:05:00Z

## 1. Scope & Motivation

Under PostgreSQL MVCC, any `UPDATE` that modifies even one indexed column
cannot use Heap-Only Tuples (HOT), forcing a new index tuple to be inserted
into **every** index on the table -- even indexes whose key columns did not
change. On `UPDATE`-heavy workloads, this "version churn" historically caused
severe B-Tree index bloat and cascading page splits. Modern PostgreSQL combats
this with two complementary leaf-page optimizations: **B-Tree deduplication**
and **bottom-up index deletion**.

## 2. B-Tree Deduplication & Posting List Tuples (`H109`)

- **Physical Representation**: Enabled by default (`deduplicate_items = on`),
  B-Tree deduplication merges duplicate key values on a leaf page into a single
  **posting list tuple** storing the key once followed by a compact array of
  heap TIDs.
- **Unlike GIN**: B-Tree posting list tuples do not expand eagerly on every
  duplicate insert; deduplication runs lazily when a leaf page is about to
  split (and during `CREATE INDEX` / `REINDEX`), preserving consistent mixed
  read-write latency.
- **Toggle Caveat**: Setting `ALTER INDEX ... SET (deduplicate_items = off)`
  stops future insertions from triggering deduplication, but does **not**
  rewrite existing posting list tuples back to standard tuples until `REINDEX`.

## 3. Bottom-Up Index Deletion for Non-HOT Version Churn (`H110`)

| Cleanup Mechanism            | Trigger                                                                                                                 | Scope                                                                                              |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| **Bottom-Up Index Deletion** | Anticipated "version churn page split" on a leaf page during insertion into an index not logically modified by `UPDATE` | Single leaf page; inspects heap visibility of candidate obsolete tuple versions to avoid splitting |
| **Top-Down `autovacuum`**    | Table-level dead-tuple thresholds                                                                                       | Full table + all indexes                                                                           |

- **Unique-Index Synergy**: Even on **unique** indexes, PostgreSQL applies
  deduplication as a fallback when a long-running transaction holds a snapshot
  that temporarily prevents bottom-up deletion from reclaiming old row
  versions. Compacting duplicate versions into a posting list buys time and
  delays page splits until the long-running snapshot exits.

## 4. `fillfactor` & Operational Tuning (`H111`)

- **Default `fillfactor = 90`**: Bottom-up index deletion relies on a small
  amount of free space on leaf pages to hold transient concurrent row versions
  before they become dead; raising `fillfactor` to `100` is only advisable for
  strictly append-only or read-only indexes.
- **Operational Takeaway**: Keeping transactions short (so snapshots do not pin
  obsolete versions) and leaving `deduplicate_items = on` dramatically curbs
  secondary-index bloat without requiring aggressive `REINDEX CONCURRENTLY`
  schedules.

## 5. Primary References

- PostgreSQL Documentation -- 65.1. B-Tree Indexes (Deduplication & Implementation):
  https://www.postgresql.org/docs/current/btree.html
- PostgreSQL Documentation -- 67.4. B-Tree Implementation (Bottom-Up Index Deletion):
  https://www.postgresql.org/docs/16/btree-implementation.html
- PostgreSQL Documentation -- `CREATE INDEX` (`deduplicate_items`, `fillfactor`):
  https://www.postgresql.org/docs/current/sql-createindex.html
