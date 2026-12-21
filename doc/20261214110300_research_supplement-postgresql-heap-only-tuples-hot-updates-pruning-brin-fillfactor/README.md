# Research Supplement: PostgreSQL Heap-Only Tuples (HOT) -- Eligibility, Pruning & `fillfactor`

- **Batch**: `21513-b155` (`code-producer-seat`)
- **Track / Cells**: Track H (`H202`-`H204`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL's [Section 66.7: Heap-Only Tuples (HOT)](https://www.postgresql.org/docs/current/storage-hot.html) and [Section 66.6: Database Page Layout](https://www.postgresql.org/docs/current/storage-page-layout.html), covering the two strict conditions for HOT updates, BRIN summarizing-index interaction, intra-page HOT pruning, `fillfactor` tuning, and `pg_stat_all_tables` observability.

## 2. Dual Eligibility Conditions for HOT Updates (`H202`)

Because PostgreSQL MVCC writes a new tuple version on every `UPDATE`, non-HOT updates must insert a new index entry into every index on the table. A **HOT update** avoids creating new index entries by chaining the updated tuple from the old tuple's line pointer on the same heap page, but only when **both** conditions hold:

1. **No indexed column is modified**: The `UPDATE` does not modify any column referenced by any index on the table -- **except** summarizing indexes (in core PostgreSQL, `BRIN` is the only summarizing index method). Even an unused secondary B-tree index on a frequently updated column (such as `updated_at`) silently disables HOT updates for every row update touching that column.
2. **Same-page free space**: The heap page containing the old tuple has enough free space to store the new tuple version.

## 3. Intra-Page HOT Pruning and Space Reclamation (`H203`)

- When a page fills or is accessed, PostgreSQL can perform lightweight **HOT pruning** without waiting for full `VACUUM`: intermediate tuple versions in a HOT chain that are no longer visible to any active transaction are removed, and their heap space and line-pointer slots are recycled immediately.
- Once a HOT chain breaks (either because an indexed column changed or because the page ran out of free space), the update falls back to a non-HOT ("cold") update on another page, inserting new entries into every index and increasing index bloat until `VACUUM` cleans them.

## 4. `fillfactor` Tuning and `pg_stat_all_tables` Monitoring (`H204`)

- **Monitoring HOT ratio**: Query `pg_stat_all_tables` / `pg_stat_user_tables` and compare `n_tup_hot_upd` against `n_tup_upd` (resettable per table via `pg_stat_reset_single_table_counters()`).
- **Tuning `fillfactor`**: Tables default to `fillfactor = 100` (packing pages completely on `INSERT`, leaving no room for initial HOT updates). Lowering `fillfactor` (for example, `70`-`85` on update-heavy tables) reserves per-page headroom for HOT updates at the cost of a larger initial table footprint and slightly more pages scanned on sequential reads.

## 5. Actionable Engineering & Lint Takeaways

1. **Audit secondary indexes on high-churn columns (`updated_at`, counters, status flags)**: Dropping or replacing an unnecessary B-tree index on a hot column can restore near-100% HOT updates and eliminate index bloat.
2. **Set `fillfactor < 100` on update-heavy tables whose indexed columns stay immutable**: Pair with `n_tup_hot_upd / n_tup_upd` monitoring before and after migration.
3. **Remember BRIN indexes do not block HOT updates**: Use BRIN for append-mostly timestamp/monotonic columns when HOT update eligibility must be preserved.

## 6. References

- [PostgreSQL Documentation: 66.7. Heap-Only Tuples (HOT)](https://www.postgresql.org/docs/current/storage-hot.html)
- [PostgreSQL Documentation: 66.6. Database Page Layout](https://www.postgresql.org/docs/current/storage-page-layout.html)
