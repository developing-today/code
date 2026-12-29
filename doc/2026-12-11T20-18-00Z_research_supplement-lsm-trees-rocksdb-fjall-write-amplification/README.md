# Research Supplement: LSM-Tree Compaction, Pure-Rust `fjall`, and Key-Value Separation (Track B: B43-B45)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track B (B43 LSM-tree leveled vs. tiered compaction and Read/Update/Memory trade-offs, B44 pure-Rust embedded LSM engines such as fjall vs. RocksDB C++ FFI and bloom-filter tuning, B45 WiscKey/BlobDB key-value separation for avoiding write-amplification cliffs on large values)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID stores both small, high-churn metadata/index records (tags, edges, doc headers) and larger content payloads (documents, snapshots, media blobs). While B-trees (SQLite/LMDB) excel at predictable point reads, write-heavy append workloads often turn to Log-Structured Merge-trees (LSM-trees) -- which carry their own compaction and write-amplification cliffs:

1. How do leveled and tiered LSM compaction strategies trade off read amplification, write amplification, and space amplification?
2. How does a pure-Rust LSM engine (`fjall`) compare with RocksDB (C++ FFI) for embedded deployment, build ergonomics, and bloom-filter read performance?
3. How does key-value separation (WiscKey / RocksDB BlobDB) prevent large values from triggering catastrophic compaction write amplification?

## 2. Primary Source Findings

### 2.1 Leveled vs. Tiered Compaction Trade-Offs (B43)

In an LSM-tree, writes append to an in-memory memtable and WAL, then flush sequentially into immutable Sorted String Tables (SSTables) on disk. Background compaction merges overlapping SSTables across levels (see [RocksDB Leveled Compaction](https://github.com/facebook/rocksdb/wiki/Leveled-Compaction)):

- **Leveled compaction**: Each level `L1..Ln` has a 10x size fanout and strictly non-overlapping key ranges within a level. Space amplification stays low (~1.1x) and point/range reads touch at most one SSTable per level, at the cost of higher write amplification (typically 10-30x as keys are rewritten down levels).
- **Tiered (universal) compaction**: Delays merging until multiple sorted runs accumulate, cutting write amplification substantially for write-heavy ingest workloads, at the expense of higher read amplification and up to 2x temporary space amplification during major compactions.

### 2.2 Pure-Rust `fjall` vs. RocksDB and Bloom Filters (B44)

RocksDB is the battle-tested C++ LSM reference with deep tuning knobs (Ribbon/Bloom filters, partitioned index/filter blocks, rate-limited background compaction) (see [RocksDB Bloom Filter Wiki](https://github.com/facebook/rocksdb/wiki/RocksDB-Bloom-Filter)), but linking C++ into a Rust workspace adds heavy cross-compilation friction and build times.

`fjall` provides a pure-Rust, LSM-tree embedded key-value store supporting multi-keyspace partitions, MVCC snapshots, prefix/range iteration, and background compaction without C++ FFI dependencies (see [fjall Repository](https://github.com/fjall-rs/fjall) and [fjall Crate Documentation](https://docs.rs/fjall/latest/fjall/)).

- **Bloom filter payoff**: Configuring ~10 bits per key in SSTable bloom filters cuts false-positive disk lookups on non-existent keys to ~1%, keeping point-read tail latency competitive with B-trees even across multiple LSM levels.

### 2.3 Key-Value Separation: WiscKey / BlobDB (B45)

Standard LSM-trees store values inline inside SSTables alongside keys. When values are several kilobytes or megabytes (e.g., rich documents, CRDT snapshots, or small media assets), rewriting those values across every compaction level multiplies SSD wear and saturates disk I/O.

RocksDB's BlobDB (inspired by the WiscKey design) separates values exceeding `min_blob_size` (e.g., 4 KiB - 64 KiB) into append-only blob log files, storing only compact `(blob_file_id, offset, length)` pointers inside the LSM tree (see [RocksDB BlobDB Wiki](https://github.com/facebook/rocksdb/wiki/BlobDB)).

- **Compaction decoupling**: Index/key compactions become tiny and fast because they shuffle only keys and small pointers, while blob files are garbage-collected independently when dead-space ratios exceed a configured threshold.

## 3. Design Implications for ID

| Workload Profile                 | Storage Guidance for ID                                                                      | Guardrail                                                                          |
| :------------------------------- | :------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------- |
| Small metadata / tags / indexes  | Keep inline in B-tree (SQLite/LMDB) or LSM SSTables with bloom filters                       | Benchmark point-read p99 and prefix-scan throughput on realistic key distributions |
| Large docs / snapshots (>16 KiB) | Separate payloads into content-addressed blob files; store only hashes/pointers in the index | Prevents LSM compaction write-amplification cliffs and SSD wear                    |
| Pure-Rust embedded option        | Evaluate `fjall` when an embedded write-heavy KV store is needed without C++ FFI             | Keep storage behind a narrow port/trait so backends stay swappable                 |
| Compaction I/O isolation         | Rate-limit background compaction and monitor write-stall metrics                             | Prevents compaction bursts from spiking interactive read/write p99 latency         |

## 4. Open Questions and Follow-Up Hooks

- At what payload size threshold (e.g., 4 KiB vs. 32 KiB) does ID's existing content-addressed blob store outperform inline KV/SQLite storage on both read latency and write amplification?
- Should ID's storage diagnostics expose live write-amplification and compaction-backlog counters alongside disk usage?

## 5. Primary Sources

1. [RocksDB Leveled Compaction](https://github.com/facebook/rocksdb/wiki/Leveled-Compaction)
2. [RocksDB BlobDB (Key-Value Separation)](https://github.com/facebook/rocksdb/wiki/BlobDB)
3. [RocksDB Bloom Filter Documentation](https://github.com/facebook/rocksdb/wiki/RocksDB-Bloom-Filter)
4. [fjall Repository (Pure-Rust LSM-Tree)](https://github.com/fjall-rs/fjall)
5. [fjall Crate Documentation](https://docs.rs/fjall/latest/fjall/)
   | Workload Profile | Storage Guidance for ID | Guardrail |
   | :--- | :--- | :--- |
   | Small metadata / tags / indexes | Keep inline in B-tree (SQLite/LMDB) or LSM SSTables with bloom filters | Benchmark point-read p99 and prefix-scan throughput on realistic key distributions |
   | Large docs / snapshots (>16 KiB) | Separate payloads into content-addressed blob files; store only hashes/pointers in the index | Prevents LSM compaction write-amplification cliffs and SSD wear |
   | Pure-Rust embedded option | Evaluate `fjall` when an embedded write-heavy KV store is needed without C++ FFI | Keep storage behind a narrow port/trait so backends stay swappable |
   | Compaction I/O isolation | Rate-limit background compaction and monitor write-stall metrics | Prevents compaction bursts from spiking interactive read/write p99 latency |
