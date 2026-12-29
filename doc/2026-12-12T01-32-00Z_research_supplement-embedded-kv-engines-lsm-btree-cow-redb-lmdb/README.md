# Track B Supplement (B52-B54): Embedded Key-Value Engines, LSM-Trees vs. B-Trees & Copy-on-Write

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Storage, Blobs & Content Addressing) -- `B52`, `B53`, `B54`
- **Created**: 2026-12-12T01:32:00Z

## 1. Scope & Motivation

ID stores content-addressed blobs alongside mutable local indexes (document tags,
backlink graphs, peer sync watermarks, and search metadata). Embedded key-value
engines eliminate external database daemon overhead, but choosing between a
Copy-on-Write (CoW) B-tree (`redb`, `LMDB`) and a Log-Structured Merge-tree
(`RocksDB`, `Pebble`) locks in fundamental trade-offs around write amplification,
tail latency, crash recovery, and FFI/build complexity.

## 2. Architecture Comparison (`B52`)

| Engine        | Data Structure                       | Implementation             | Concurrency Model                                   | Strengths                                                                                          | Key Risks                                                                                                      |
| ------------- | ------------------------------------ | -------------------------- | --------------------------------------------------- | -------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| **`redb`**    | Copy-on-Write B-tree                 | Pure Rust (zero C/C++ FFI) | Single writer, multiple concurrent MVCC readers     | ACID transactions, typed tables, simple Cargo build, crash-safe dual-root commit                   | Higher write amplification on small random single-key commits; file compaction needed after heavy churn        |
| **`LMDB`**    | Memory-mapped CoW B+tree             | C library (FFI in Rust)    | Single writer, lock-free multi-process MVCC readers | Zero-copy mmap reads, ultra-low read latency, battle-tested crash safety                           | Fixed upfront `mapsize`, long-lived readers block freelist reuse, unsafe Rust FFI surface around mmap aliasing |
| **`RocksDB`** | LSM-tree (WAL + MemTable + SSTables) | C++ library                | Concurrent writers + MVCC snapshots                 | High sustained random write throughput, tunable leveled/universal compaction, prefix bloom filters | C++ build/link weight, compaction stalls, higher read amplification without tuned block cache/bloom filters    |
| **`Pebble`**  | LSM-tree (RocksDB-inspired)          | Pure Go (reference design) | Concurrent writers + snapshots                      | Clean modern LSM design (range keys, manifest-based recovery, predictable compaction pacing)       | Go ecosystem (architectural reference rather than direct Rust dependency)                                      |

Primary references:

- `redb` crate documentation: https://docs.rs/redb/latest/redb/
- `redb` repository & design notes: https://github.com/cberner/redb
- Symas LMDB architecture overview: https://www.symas.com/lmdb.php
- RocksDB official site & architecture: https://rocksdb.org/
- CockroachDB Pebble LSM engine: https://github.com/cockroachdb/pebble

## 3. Amplification, Durability & MVCC Semantics (`B53`)

Every embedded KV engine navigates the RUM conjecture (Read, Update/Write, and
Memory/Space overhead):

- **CoW B-trees (`redb`, `LMDB`)**: A single key update copies every page along the
  root-to-leaf path (depth ~3-4) and atomically swaps a root superblock pointer on
  `fsync`. This gives instantaneous crash recovery (no WAL replay) and O(log N)
  point/range reads, at the cost of higher write amplification if transactions commit
  one small key at a time instead of batching.
- **LSM-trees (`RocksDB`, `Pebble`)**: Writes append sequentially to a WAL and an
  in-memory MemTable, flushing immutable sorted SSTables to disk and merging them
  asynchronously via compaction. This maximizes random write throughput and compresses
  cold data well, but requires bloom filters and block caches to keep point-read
  latency low and incurs background compaction I/O.
- **Snapshot & Freelist Hygiene**: In both CoW B-trees and LSM engines, holding a read
  transaction open indefinitely prevents old pages or obsolete SSTables from being
  reclaimed, causing unbounded disk growth.

## 4. Operational Fit for ID (`B54`)

ID's workload is predominantly **read-heavy metadata lookups and range scans** paired
with **batched writes** (sync batches, indexing passes, blob metadata commits), and
places high value on a clean pure-Rust build without C++ toolchain friction:

1. **CoW B-tree (`redb`)** fits local ID node metadata and secondary indexes well:
   typed Rust tables prevent key-encoding bugs, zero-FFI builds simplify cross-compilation
   (Linux/macOS/Windows), and dual-root commits guarantee ACID recovery after power loss.
2. **Batching Rule**: Group related metadata updates (e.g., all backlinks and tag
   entries for a document revision) into a single write transaction to amortize CoW
   page copies and `fsync` latency.
3. **Reader Lifetime Bound**: Never hold an MVCC read transaction across async `.await`
   points or network I/O; clone small result sets and drop the read guard promptly so
   freelist pages recycle cleanly.
4. **Blob Separation**: Keep large immutable payloads in the content-addressed blob
   store (`iroh-blobs` / filesystem store) and store only compact digests and metadata
   in the embedded KV engine to avoid B-tree page bloat.
   | Engine | Data Structure | Implementation | Concurrency Model | Strengths | Key Risks |
   | --- | --- | --- | --- | --- | --- |
   | **`redb`** | Copy-on-Write B-tree | Pure Rust (zero C/C++ FFI) | Single writer, multiple concurrent MVCC readers | ACID transactions, typed tables, simple Cargo build, crash-safe dual-root commit | Higher write amplification on small random single-key commits; file compaction needed after heavy churn |
   | **`LMDB`** | Memory-mapped CoW B+tree | C library (FFI in Rust) | Single writer, lock-free multi-process MVCC readers | Zero-copy mmap reads, ultra-low read latency, battle-tested crash safety | Fixed upfront `mapsize`, long-lived readers block freelist reuse, unsafe Rust FFI surface around mmap aliasing |
   | **`RocksDB`** | LSM-tree (WAL + MemTable + SSTables) | C++ library | Concurrent writers + MVCC snapshots | High sustained random write throughput, tunable leveled/universal compaction, prefix bloom filters | C++ build/link weight, compaction stalls, higher read amplification without tuned block cache/bloom filters |
   | **`Pebble`** | LSM-tree (RocksDB-inspired) | Pure Go (reference design) | Concurrent writers + snapshots | Clean modern LSM design (range keys, manifest-based recovery, predictable compaction pacing) | Go ecosystem (architectural reference rather than direct Rust dependency) |
