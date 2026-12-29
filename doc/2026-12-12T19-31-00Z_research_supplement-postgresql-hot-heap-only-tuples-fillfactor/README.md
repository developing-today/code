# Track H Supplement (H97-H99): PostgreSQL Heap-Only Tuples (HOT) Updates & fillfactor Tuning

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Databases, Storage Engines & SQL) -- `H97`, `H98`, `H99`
- **Created**: 2026-12-12T19:31:00Z

## 1. Scope & Motivation

Because PostgreSQL implements MVCC by appending a new tuple version on every
`UPDATE`, naive updates force new index entries across every index on the table
and accelerate index bloat. Heap-Only Tuples (HOT) eliminate index writes on
eligible updates by chaining new tuple versions inside the same heap page and
allowing opportunistic in-page pruning during normal queries.

## 2. Eligibility Conditions & Mechanics (`H97`)

| Requirement                      | Rule                                                                                                                       | Consequence if Violated                                                                             |
| -------------------------------- | -------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| **No Indexed Columns Modified**  | The `UPDATE` must not alter any column referenced by any index on the table (excluding summarizing indexes such as `BRIN`) | Falls back to a non-HOT ("cold") update; every index receives a new entry pointing to the new tuple |
| **Free Space on Same Heap Page** | The heap page containing the old tuple must have enough free space to store the updated tuple version                      | New tuple migrates to another page; HOT chain breaks and new index entries are written              |

- **Redirected Line Pointers & Opportunistic Pruning**: Indexes continue to
  point to the original page item identifier (root line pointer). During normal
  operations -- including `SELECT` scans -- PostgreSQL can prune dead
  intermediate HOT tuple versions on the page, convert the root item identifier
  to a redirect pointing to the oldest still-visible version, and immediately
  reclaim the dead line pointers without waiting for `VACUUM`.

## 3. Tuning `fillfactor` & Monitoring HOT Ratio (`H98`)

- **Table `fillfactor`**: By default, heap tables use `fillfactor = 100`
  (packing pages completely full on `INSERT`). For update-heavy tables where
  non-indexed columns change frequently, lowering `fillfactor` (commonly to
  `70`-`90`, or `50`-`70` on extreme hot-row workloads) reserves free space on
  each page for same-page HOT updates.
- **Trade-Off**: Lowering `fillfactor` increases table footprint and sequential
  scan I/O; measure the actual HOT ratio via `pg_stat_all_tables` /
  `pg_stat_user_tables` (`n_tup_hot_upd` vs `n_tup_upd`) before and after
  tuning.

## 4. Operational Best Practices (`H99`)

- **Avoid Gratuitous Indexes on Frequently Updated Columns**: Adding an index
  on a high-churn status or `updated_at` column disqualifies every update to
  that column from HOT, amplifying write I/O across _all_ indexes on the table.
- **Rewrite Required After Changing `fillfactor`**: `ALTER TABLE t SET (fillfactor = 80)`
  only applies to newly filled pages; existing full pages need a rewrite (e.g.,
  `VACUUM FULL` or `pg_repack`) or natural tuple churn to realize the reserved
  free space.

## 5. Primary References

- PostgreSQL Documentation -- Heap-Only Tuples (HOT):
  https://www.postgresql.org/docs/current/storage-hot.html
