# PostgreSQL `contrib/pg_buffercache`: Shared Buffer Inspection, Lock-Free Snapshot Caveats, and NUMA/OS Page Views

- **Batch**: `21513-b211` (Track H, items `H277`-`H279`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**: [PostgreSQL Documentation -- Appendix F.25 `pg_buffercache`](https://www.postgresql.org/docs/current/pgbuffercache.html)

## 1. Real-Time Shared Buffer View (`H277`)

`pg_buffercache` exposes one row per slot (`bufferid` from `1..shared_buffers`) in PostgreSQL's shared buffer pool:

| Column                                        | Type                 | Meaning                                                                                                                                |
| --------------------------------------------- | -------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `bufferid`                                    | `integer`            | Slot index in `1..shared_buffers`.                                                                                                     |
| `relfilenode`, `reltablespace`, `reldatabase` | `oid`                | Relation filenode, tablespace OID, and database OID (`0` for shared system catalogs; all `NULL` except `bufferid` for unused buffers). |
| `relforknumber`, `relblocknumber`             | `smallint`, `bigint` | Fork index and page offset within the relation.                                                                                        |
| `isdirty`                                     | `boolean`            | Whether the cached page has unflushed modifications.                                                                                   |
| `usagecount`                                  | `smallint`           | Clock-sweep access counter indicating page warmth.                                                                                     |
| `pinning_backends`                            | `integer`            | Count of backends currently pinning the buffer.                                                                                        |

- **Cross-database join guard**: Because `shared_buffers` is cluster-wide, rows belong to all databases. When joining `pg_buffercache` against `pg_class`, filter on `reldatabase IN (0, (SELECT oid FROM pg_database WHERE datname = current_database()))` to avoid missing or mismatched relation joins.

## 2. Lock-Free Snapshot Trade-Offs and Testing Utilities (`H278`)

- **No global buffer-manager lock**: To minimize disruption to production workloads, `pg_buffercache` does not take buffer-manager locks while copying state. Consequently, each individual buffer row is self-consistent, but the full view is not an atomic cluster-wide snapshot.
- **Superuser testing helpers**: The module also provides superuser-only functions for low-level testing (such as `pg_buffercache_evict` and `pg_buffercache_mark_dirty_all()`, which marks all unpinned shared buffers dirty).

## 3. OS Page and NUMA Views (`H279`)

PostgreSQL's `pg_buffercache` also exposes `pg_buffercache_os_pages` (`bufferid`, `os_page_num`) and `pg_buffercache_numa` (`bufferid`, `os_page_num`, `numa_node`):

- **High-cost warning**: Querying `pg_buffercache_numa` touches every memory page in the shared memory segment to resolve its NUMA node. On first execution (or on unallocated huge/OS pages), this forces immediate allocation -- potentially concentrating unallocated shared memory onto a single NUMA node -- and remains expensive on repeat queries, so high-frequency polling is explicitly discouraged.

## 4. Operational Audit Checklist

- Always filter `reldatabase` to the current database OID plus `0` when joining `pg_buffercache` to `pg_class`.
- Avoid polling `pg_buffercache_numa` on short monitoring intervals; reserve it for deliberate post-startup NUMA locality diagnostics.
  | Column | Type | Meaning |
  | --- | --- | --- |
  | `bufferid` | `integer` | Slot index in `1..shared_buffers`. |
  | `relfilenode`, `reltablespace`, `reldatabase` | `oid` | Relation filenode, tablespace OID, and database OID (`0` for shared system catalogs; all `NULL` except `bufferid` for unused buffers). |
  | `relforknumber`, `relblocknumber` | `smallint`, `bigint` | Fork index and page offset within the relation. |
  | `isdirty` | `boolean` | Whether the cached page has unflushed modifications. |
  | `usagecount` | `smallint` | Clock-sweep access counter indicating page warmth. |
  | `pinning_backends` | `integer` | Count of backends currently pinning the buffer. |
