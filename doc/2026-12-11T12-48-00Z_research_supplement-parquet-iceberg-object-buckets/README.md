# Supplement — Analytical & Archival Object Buckets (`ObjectBucketPort`): Parquet, Iceberg, Arrow, and Litestream

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track B record, §1.2D (`IDEA-0444`, `ObjectBucketPort`) — [`doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md`](../2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md)
- **Cells covered:** `B22`–`B24` (batch `21513-b17`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track B §1.2D (`IDEA-0444`) defines two distinct object-bucket patterns behind `ObjectBucketPort`:

1. **Compacted columnar snapshots (Parquet + Iceberg)** for TB-scale graph analytics, historical exports, and cheap cold storage on S3/R2-compatible buckets.
2. **Whole SQLite databases parked in object storage** (replicated continuously via WAL shipping) for low-ops single-world hubs and instant point-in-time recovery.

This supplement grounds both patterns in five primary storage specifications.

## 2. Columnar cold-tier snapshots — Apache Parquet, Iceberg & Arrow (`B22`)

- **Apache Parquet File Format (source S1):** Organizes tabular records into **row groups**, each split into **column chunks** and compressed **pages**, with a self-describing footer storing schema, byte offsets, and per-column min/max statistics. Readers on S3/R2 fetch only the footer plus the exact byte ranges of required columns and non-pruned row groups, turning TB scans into small HTTP Range reads.
- **Apache Iceberg Table Format (source S2):** Layers ACID snapshot isolation, schema evolution, and hidden partitioning over immutable Parquet files via a tree of **metadata JSON -> manifest lists -> manifest files -> data files**. Readers at snapshot $S_k$ never observe half-written compactions, and time-travel queries simply resolve an earlier snapshot pointer.
- **Apache Arrow Columnar Format (source S5):** Standardizes an in-memory, zero-copy columnar buffer layout (`RecordBatch`, IPC streams) aligned with Parquet's logical types, allowing Rust analytical engines (DataFusion, DuckDB, Polars) to scan Parquet exports without row-by-row deserialization.
- **Inference for ID:** Exporting compacted graph triple/entity partitions and journal segments as immutable Parquet files indexed by an Iceberg-style manifest tree gives Shape 3/4 hubs cheap archival storage and reproducible offline analytics without inflating hot `redb`/SQLite working sets.

## 3. SQLite WAL & continuous object-bucket replication — Litestream (`B23`)

- **SQLite Write-Ahead Logging (source S4):** Appends committed page frames to a sequential `-wal` file rather than overwriting the main database file in place, allowing concurrent readers to see a consistent snapshot while a single writer appends frames.
- **Litestream Architecture (source S3):** Runs alongside a SQLite database, holds a read lock to prevent unshipped WAL frames from being checkpointed away prematurely, streams compressed WAL segments to S3-compatible object storage every few seconds, and periodically uploads full base snapshots so any node can restore to any point-in-time transaction with zero managed database cluster.

## 4. Decision matrix for `ObjectBucketPort` (`B24`)

| Workload Pattern                             | Recommended Format                        | Recovery / Query Strength                                             | Cost / Complexity Trade-off                                            | Source     |
| :------------------------------------------- | :---------------------------------------- | :-------------------------------------------------------------------- | :--------------------------------------------------------------------- | :--------- |
| **Per-world backup & single-node hub DR**    | SQLite WAL + Litestream snapshots         | Seconds-level RPO, zero managed DB ops, instant local restore         | Single-writer per world DB; not meant for cross-world TB SQL analytics | S3, S4     |
| **Multi-world archive & TB graph analytics** | Immutable Parquet + Iceberg manifest tree | Column/row-group pruning via Range reads; atomic snapshot time travel | Requires periodic compaction jobs to avoid small-file proliferation    | S1, S2, S5 |

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** Apache Parquet — _File Format Specification_: <https://parquet.apache.org/docs/file-format/>
- **S2:** Apache Iceberg — _Table Format Specification_: <https://iceberg.apache.org/spec/>
- **S3:** Litestream — _How It Works_: <https://litestream.io/how-it-works/>
- **S4:** SQLite Documentation — _Write-Ahead Logging (WAL)_: <https://sqlite.org/wal.html>
- **S5:** Apache Arrow — _Arrow Columnar Format_: <https://arrow.apache.org/docs/format/Columnar.html>
  | Workload Pattern | Recommended Format | Recovery / Query Strength | Cost / Complexity Trade-off | Source |
  | :--- | :--- | :--- | :--- | :--- |
  | **Per-world backup & single-node hub DR** | SQLite WAL + Litestream snapshots | Seconds-level RPO, zero managed DB ops, instant local restore | Single-writer per world DB; not meant for cross-world TB SQL analytics | S3, S4 |
  | **Multi-world archive & TB graph analytics** | Immutable Parquet + Iceberg manifest tree | Column/row-group pruning via Range reads; atomic snapshot time travel | Requires periodic compaction jobs to avoid small-file proliferation | S1, S2, S5 |
- **S1:** Apache Parquet — _File Format Specification_: <https://parquet.apache.org/docs/file-format/>
- **S2:** Apache Iceberg — _Table Format Specification_: <https://iceberg.apache.org/spec/>
- **S3:** Litestream — _How It Works_: <https://litestream.io/how-it-works/>
- **S4:** SQLite Documentation — _Write-Ahead Logging (WAL)_: <https://sqlite.org/wal.html>
- **S5:** Apache Arrow — _Arrow Columnar Format_: <https://arrow.apache.org/docs/format/Columnar.html>
