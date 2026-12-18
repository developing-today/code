# Research Supplement: WiscKey -- Separating Keys from Values in SSD-Conscious Storage (USENIX FAST 2016)

- **Batch**: `21513-b275`
- **Track / Cells**: Track A (`A364`-`A366`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Motivation and LSM-Tree I/O Amplification

Traditional Log-Structured Merge-tree (LSM-tree) key-value stores such as LevelDB and RocksDB were designed around hard-disk characteristics where sequential writes are orders of magnitude faster than random writes. While LSM-trees amortize random writes into sequential SSTable flushes and level-by-level compactions, repeatedly rewriting full key-value pairs across levels L0 through L6 produces severe write amplification (often exceeding 50x across L1-L6) and high read amplification (the WiscKey authors compute worst-case LevelDB read amplification of up to 336x for 1 KB key-value pairs across 14 SSTable checks).

Solid-state drives (SSDs) offer high parallel random-read throughput alongside sequential write bandwidth. WiscKey (Lu, Pillai, Arpaci-Dusseau, and Arpaci-Dusseau, University of Wisconsin-Madison, USENIX FAST 2016) exploits SSD random-read parallelism by decoupling key indexing from value storage.

## 2. Core Architecture: LSM-Tree Index + Value Log (vLog)

| Component          | Stored Content                                                       | Access Pattern                                                                                             |
| ------------------ | -------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| LSM-Tree           | Sorted keys + compact value pointers (`vLog` offset and size)        | Sequential compaction of small metadata; high in-memory cache hit ratio for indexes and Bloom filters      |
| Value Log (`vLog`) | Append-only sequence of `(key_size, value_size, key, value)` records | Sequential append on writes; direct SSD random reads on point lookups; parallel prefetching on range scans |

### Key Design Properties

1. **Compact LSM-Tree**: Because values are excluded from SSTables, the LSM-tree shrinks dramatically (by an order of magnitude or more for kilobyte-scale values), allowing more index blocks, Bloom filters, and L0/L1 metadata to stay resident in RAM.
2. **Reduced Write Amplification**: Compactions only sort and rewrite keys plus fixed-size value pointers rather than copying large values repeatedly across levels.
3. **SSD-Parallel Range Queries and Snapshots**: WiscKey preserves standard LSM-tree APIs (range queries and point-in-time snapshots). Because keys remain sorted in the LSM-tree, range scans read key pointers sequentially from the LSM-tree and issue parallel asynchronous SSD reads to prefetch values from the `vLog`.
4. **Online Garbage Collection (GC)**: Storing the key alongside each value in the `vLog` allows the garbage collector to scan `vLog` segments, query the LSM-tree to check whether each entry is still live, append live records to the `vLog` tail, update pointers in the LSM-tree, and reclaim obsolete `vLog` space without scanning the entire LSM-tree.

## 3. Empirical Results and Industry Adoption

- **Reported FAST 2016 Benchmarks**: Microbenchmarks in the WiscKey paper report **2.5x-111x** faster database loading and **1.6x-14x** faster random lookups compared to LevelDB, while outperforming both LevelDB and RocksDB across all six YCSB workloads.
- **Production Derivatives**: Key-value separation directly inspired **BadgerDB** (Go-native LSM + value log) and **Titan** (PingCAP's RocksDB plugin storing large values in `BlobFile` segments with sampling-based garbage collection).

## 4. Trade-Offs and Engineering Considerations

- **Small Values**: When value sizes are tiny (comparable to key + pointer overhead), key-value separation loses its compaction advantage while adding an extra `vLog` indirection hop on reads. Production derivatives therefore apply a configurable value-size threshold.
- **GC vs. Foreground Contention**: Aggressive `vLog` garbage collection reintroduces LSM-tree pointer updates and write amplification; tuning discardable-ratio thresholds and scheduling GC outside bulk-load phases is essential.

## 5. Primary Sources

- [USENIX FAST 2016 Presentation: WiscKey (Lu et al.)](https://www.usenix.org/conference/fast16/technical-sessions/presentation/lu)
- [USENIX FAST 2016 Paper PDF: WiscKey: Separating Keys from Values in SSD-Conscious Storage](https://files.usenix.org/s3fs-public/cdn/fast16-papers-lu.pdf)
