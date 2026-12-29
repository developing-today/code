# Research Supplement: PostgreSQL `amcheck` (`bt_index_check`, `bt_index_parent_check`, `verify_heapam`)

- **Batch**: `21513-b148` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H193`-`H195`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement summarizes PostgreSQL's [F.1. `amcheck` module](https://www.postgresql.org/docs/current/amcheck.html) (and its parallel client wrapper `pg_amcheck`), covering B-Tree structural verification, heap page verification, locking implications, and logical corruption classes that storage-level data checksums cannot detect.

## 2. B-Tree Verification Functions and Lock Trade-Offs (`H193`)

`amcheck` exposes two primary B-Tree verification functions (implemented in [`contrib/amcheck/verify_nbtree.c`](https://doxygen.postgresql.org/verify__nbtree_8c_source.html)):

| Function                                                                 | Locks Acquired                    | Checks Performed                                                                                                                                                                        | Production Impact                                                                                               |
| ------------------------------------------------------------------------ | --------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| `bt_index_check(index, heapallindexed, checkunique)`                     | `AccessShareLock` on heap & index | Sibling/page-level key ordering invariants, optional `heapallindexed` (every live heap tuple exists in index), optional `checkunique`. Does **not** check parent/child page invariants. | Online-safe; blocks only `ACCESS EXCLUSIVE` DDL (like `VACUUM FULL`, `ALTER TABLE`).                            |
| `bt_index_parent_check(index, heapallindexed, rootdescend, checkunique)` | `ShareLock` on heap & index       | All `bt_index_check` invariants **plus** parent/child downlink consistency and optional `rootdescend` (re-finding every tuple from root).                                               | Blocks concurrent writes (`INSERT`/`UPDATE`/`DELETE`) while running; prefer on standbys or maintenance windows. |

- **`heapallindexed`**: Performs an additional scan of the associated heap table to verify that all indexable heap tuples are present in the index, catching silent index-vs-heap divergence that normal queries never cross-check.
- **Error behavior**: Both B-Tree functions return `void` on success and raise an `ERROR` on the first invariant violation detected.

## 3. Heap Verification with `verify_heapam` (`H194`)

`verify_heapam(relation, on_error_stop, check_toast, skip, startblock, endblock)` inspects heap pages (and optionally associated TOAST pointers) and returns one row per detected corruption (`blkno`, `offnum`, `attnum`, `msg`) instead of aborting on the first issue when `on_error_stop := false`:

- **`skip` modes**: `'none'` (default), `'all-frozen'`, or `'all-visible'` (leveraging the visibility map to skip unchanged pages during routine sweeps).
- **Block range bounds**: Specifying `startblock` or `endblock` outside the current relation size raises an error; concurrent `TRUNCATE` or `DROP` on busy tables requires graceful handling (which [`pg_amcheck`](https://doxygen.postgresql.org/pg__amcheck_8c.html) orchestrates across parallel worker slots).

## 4. Failure Modes Caught Beyond Data Checksums (`H195`)

Per the official [`amcheck` documentation](https://www.postgresql.org/docs/current/amcheck.html), `amcheck` catches logical corruption that page checksums miss:

1. **OS collation drift across primary/standby or OS upgrades**: When `glibc` / OS collation rules change between a primary and a streaming standby (or after an OS upgrade), B-Tree ordering for collatable `text` columns silently breaks even though every page checksum is valid. Running `bt_index_check` / `pg_amcheck` on standbys surfaces collation-induced index corruption early.
2. **Heap/index structural mismatches**: Detected via `heapallindexed := true`.
3. **Shared-buffer vs. disk caveat**: `amcheck` inspects pages in `shared_buffers` on buffer hits rather than forcing disk reads; enabling `data_checksums` remains complementary because checksum verification fires when reading blocks from storage into buffers.

## 5. Actionable Engineering & Lint Takeaways

1. **Schedule `pg_amcheck` after every OS/glibc upgrade and periodically on replicas**: Default to `bt_index_check(..., heapallindexed := true)` on live primaries (`AccessShareLock`) and reserve `bt_index_parent_check` (`ShareLock`) for standbys or maintenance windows.
2. **Guard against `ShareLock` on primary**: Automation/runbook linters should flag `bt_index_parent_check` or `pg_amcheck --parent-check` targeting primary write nodes during peak traffic.
3. **Never rely on `data_checksums` alone for collation safety**: Pair checksums with periodic `amcheck` runs and PostgreSQL collation version tracking.

## 6. References

- [PostgreSQL Documentation: F.1. amcheck -- tools to verify table and index consistency](https://www.postgresql.org/docs/current/amcheck.html)
- [PostgreSQL Source: contrib/amcheck/verify_nbtree.c](https://doxygen.postgresql.org/verify__nbtree_8c_source.html)
- [PostgreSQL Source: src/bin/pg_amcheck/pg_amcheck.c](https://doxygen.postgresql.org/pg__amcheck_8c.html)
  | Function | Locks Acquired | Checks Performed | Production Impact |
  | --- | --- | --- | --- |
  | `bt_index_check(index, heapallindexed, checkunique)` | `AccessShareLock` on heap & index | Sibling/page-level key ordering invariants, optional `heapallindexed` (every live heap tuple exists in index), optional `checkunique`. Does **not** check parent/child page invariants. | Online-safe; blocks only `ACCESS EXCLUSIVE` DDL (like `VACUUM FULL`, `ALTER TABLE`). |
  | `bt_index_parent_check(index, heapallindexed, rootdescend, checkunique)` | `ShareLock` on heap & index | All `bt_index_check` invariants **plus** parent/child downlink consistency and optional `rootdescend` (re-finding every tuple from root). | Blocks concurrent writes (`INSERT`/`UPDATE`/`DELETE`) while running; prefer on standbys or maintenance windows. |
