# Research Supplement: PostgreSQL `pageinspect` -- Low-Level Raw Page Diagnostics

- **Batch**: `21513-b184` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H241`-`H243`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [PostgreSQL Documentation: F.23. `pageinspect`](https://www.postgresql.org/docs/current/pageinspect.html) and [PIGSTY Extension Reference: `pageinspect`](https://pigsty.io/ext/e/pageinspect/), detailing superuser-only low-level inspection of heap, FSM, VM, B-tree, BRIN, GIN, GiST, and Hash database pages.

## 2. Raw Page Acquisition & Checksum Verification (`H241`)

- **Superuser-only access**: Every function in `pageinspect` is restricted to PostgreSQL superusers because it reads raw on-disk page bytes directly without MVCC visibility filtering.
- **`get_raw_page(relname, fork, blkno)`**: Returns a single time-consistent `bytea` snapshot of block `blkno` from fork `'main'`, `'fsm'` (free space map), `'vm'` (visibility map), or `'init'`. The two-argument shorthand `get_raw_page(relname, blkno)` defaults to `'main'`.
- **`page_header(page)` & `page_checksum(page, blkno)`**: `page_header` exposes `lsn`, `checksum`, `flags`, `lower`, `upper`, `special`, `pagesize`, and `version`. Comparing `page_checksum(page, blkno)` against `page_header(page).checksum` verifies block integrity on clusters with data checksums enabled.

## 3. Heap Tuple & Visibility Diagnostics (`H242`)

- **`heap_page_items(page)`**: Lists every line pointer on a heap page along with tuple headers and raw tuple data, including dead and uncommitted tuples invisible to the caller's MVCC snapshot.
- **`heap_tuple_infomask_flags` & `heap_page_item_attrs`**: `heap_tuple_infomask_flags` decodes `t_infomask` and `t_infomask2` bitflags (such as hint bits, HOT-updated flags, and lock bits) into human-readable labels, while `heap_page_item_attrs` splits tuple payloads into typed column values with optional `do_detoast`.

## 4. Index Structure Inspection (`H243`)

- **B-tree diagnostics**: `bt_metap(relname)` inspects the B-tree metapage (root block, tree level, fastroot); `bt_page_stats(relname, blkno)` and `bt_multi_page_stats` summarize live/dead item counts, free space, and page type; `bt_page_items` lists individual index entries (`itemoffset`, `ctid`, `itemlen`, `data`), including posting lists from B-tree deduplication.
- **Additional access methods**: Dedicated helpers exist for `fsm_page_contents`, `brin_page_type` / `brin_page_items`, `gin_metapage_info` / `gin_leafpage_items`, `gist_page_items`, and `hash_page_type` / `hash_page_stats`.

## 5. Actionable Engineering Takeaways

1. **Use `page_header` + `page_checksum` during suspected storage corruption triage**: Quickly distinguishes genuine block corruption from checksums-disabled noise without taking the relation offline.
2. **Combine `heap_page_items` with `heap_tuple_infomask_flags` to diagnose vacuum stalls**: Reveals whether dead line pointers are blocked by HOT chains, long-running snapshots, or unresolved multixact locks.
3. **Restrict `pageinspect` execution to isolated diagnostic sessions**: Because it bypasses row-level visibility and requires superuser privileges, never expose `pageinspect` functions to application roles.

## 6. References

- [PostgreSQL Documentation: F.23. `pageinspect` -- low-level inspection of database pages](https://www.postgresql.org/docs/current/pageinspect.html)
- [PIGSTY Extension Catalog: `pageinspect` Usage Reference](https://pigsty.io/ext/e/pageinspect/)
