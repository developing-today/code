# Research Supplement: Embedded MVCC Stores, WAL Streaming, and Columnar Pushdown (Track B: B28-B30)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track B (B28 SQLite WAL mode and Litestream replication, B29 LMDB and redb copy-on-write B-tree MVCC, B30 DuckDB and Apache Arrow columnar analytics)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

This supplement compares embedded local storage engines for ID's client and single-node host tiers:

1. How does SQLite WAL mode enable concurrent readers with a single writer, and how does Litestream stream WAL frames to object storage for low-cost durability?
2. How do copy-on-write B-tree stores (LMDB and pure-Rust `redb`) deliver crash-safe MVCC snapshots without a separate write-ahead log?
3. When should local analytical queries (aggregations, timelines, exports) offload to a vectorized columnar engine (DuckDB / Apache Arrow)?

## 2. Primary Source Findings

### 2.1 SQLite WAL Mode and Litestream Replication (B28)

In Write-Ahead Logging (WAL) mode, SQLite appends modified pages to a separate `-wal` file rather than overwriting the main database file in place (see [SQLite Write-Ahead Logging](https://www.sqlite.org/wal.html)).

- **Non-blocking readers**: Readers record an end-mark in the WAL index and view a consistent snapshot while a concurrent writer appends new frames.
- **Checkpoint discipline**: Long-lived read transactions prevent checkpoints from resetting the WAL, which can cause unbounded WAL growth unless reader lifetimes are bounded.
- **Continuous off-box backup**: Litestream monitors the SQLite WAL file and continuously streams changed frames as compressed snapshots and incremental segments to S3-compatible object storage without modifying application queries (see [Litestream: How It Works](https://litestream.io/how-it-works/)).

### 2.2 LMDB and redb Copy-on-Write B-Tree MVCC (B29)

LMDB and pure-Rust `redb` implement single-writer, multi-reader ACID key-value stores using copy-on-write (CoW) B-trees with dual alternating meta-pages (see [Symas LMDB](https://www.symas.com/lmdb) and [redb Repository](https://github.com/cberner/redb)).

- **Zero-WAL atomic commits**: Writes allocate fresh pages along the path from modified leaves to a new root, then atomically flip the active meta-page pointer; crash recovery is instantaneous with no log replay.
- **Memory-mapped vs. explicit-buffer trade-offs**: LMDB maps the entire database into virtual address space for zero-copy reads (requiring careful handling of file-system corruption and fixed map-size limits), whereas `redb` provides a safe pure-Rust API with typed tables and automatic file growth.

### 2.3 DuckDB and Apache Arrow Columnar Pushdown (B30)

Row-oriented embedded stores excel at point lookups and transactional updates, while wide scans and aggregations over large histories perform orders of magnitude faster in columnar formats (see [DuckDB Documentation](https://duckdb.org/docs/) and [Apache Arrow Documentation](https://arrow.apache.org/docs/)).

- **Vectorized execution**: DuckDB processes column vectors in CPU cache-sized batches with predicate pushdown and Parquet/Arrow zero-copy interchange.
- **Hybrid local architecture**: Keeping transactional state in SQLite or `redb` while exporting analytical snapshots to Arrow/Parquet lets local dashboards and search/telemetry queries run without stalling interactive writes.

## 3. Comparative Summary

| Engine                    | Storage Structure         | Concurrency Model           | Crash Recovery          | Best Fit in ID                                           |
| ------------------------- | ------------------------- | --------------------------- | ----------------------- | -------------------------------------------------------- |
| SQLite (WAL) + Litestream | B-tree + append-only WAL  | 1 writer, N readers         | WAL replay on open      | Relational workspace metadata, FTS, object-store backups |
| LMDB / redb               | Copy-on-write B-tree      | 1 writer, N readers (MVCC)  | Instant meta-page root  | High-throughput KV indexes, content-ID lookup tables     |
| DuckDB / Arrow            | Columnar blocks / vectors | Vectorized analytical scans | WAL / immutable Parquet | Local analytics, bulk exports, timeline rollups          |

## 4. Design Takeaways for ID

1. **Bound read-transaction lifetimes**: Both SQLite WAL and CoW B-tree stores (`redb`/LMDB) hold old pages until active readers finish; enforce short-lived read snapshots in ID query handlers.
2. **Use pure-Rust `redb` for typed KV indexes and SQLite for relational/FTS queries**: Matching engine strengths avoids reinventing B-trees or full-text search.
3. **Adopt Arrow/Parquet for bulk export and analytical inspection**: Standardized columnar formats give users portable data ownership and fast ad-hoc queries outside ID.

## 5. References

1. [SQLite Write-Ahead Logging](https://www.sqlite.org/wal.html)
2. [Litestream: How It Works](https://litestream.io/how-it-works/)
3. [Symas LMDB](https://www.symas.com/lmdb)
4. [redb Repository](https://github.com/cberner/redb)
5. [DuckDB Documentation](https://duckdb.org/docs/)
6. [Apache Arrow Documentation](https://arrow.apache.org/docs/)
   | Engine | Storage Structure | Concurrency Model | Crash Recovery | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | SQLite (WAL) + Litestream | B-tree + append-only WAL | 1 writer, N readers | WAL replay on open | Relational workspace metadata, FTS, object-store backups |
   | LMDB / redb | Copy-on-write B-tree | 1 writer, N readers (MVCC) | Instant meta-page root | High-throughput KV indexes, content-ID lookup tables |
   | DuckDB / Arrow | Columnar blocks / vectors | Vectorized analytical scans | WAL / immutable Parquet | Local analytics, bulk exports, timeline rollups |
