# Research Supplement: PebblesDB -- Fragmented Log-Structured Merge Trees (SOSP 2017)

- **Batch**: `21513-b277`
- **Track / Cells**: Track A (`A367`-`A369`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Problem: Compaction Write Amplification in Leveled LSM-Trees

In classic leveled LSM-trees (LevelDB, RocksDB), every level L1..Lk maintains strictly non-overlapping sorted SSTables. Pushing a single SSTable from level Li into Li+1 requires reading, merge-sorting, and rewriting all overlapping SSTables in Li+1 (typically a 10x size ratio per level), yielding high write amplification that degrades write throughput and accelerates SSD flash wear.

PebblesDB (Raju et al., SOSP 2017) introduces the **Fragmented Log-Structured Merge Tree (FLSM)** to slash write amplification while keeping values inline (unlike key-value separation designs such as WiscKey).

## 2. FLSM Architecture: Guards and Fragmented Levels

| Design Element            | Classic Leveled LSM                                             | PebblesDB FLSM                                                                                                                                                                               |
| ------------------------- | --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Level Key-Range Invariant | Strictly non-overlapping SSTables at L1..Lk                     | Overlapping SSTables permitted within each guard partition on non-bottom levels                                                                                                              |
| Key-Space Partitioning    | Per-SSTable min/max bounds                                      | **Guards**: probabilistically selected boundary keys (inspired by skip lists) partitioning each level into contiguous key ranges                                                             |
| Compaction Behavior       | Merge-rewrites overlapping SSTables in Li+1 on every level push | Splits incoming SSTables along guard boundaries of Li+1 and appends them without rewriting existing SSTables in Li+1; full merge-compaction is deferred until guard/level thresholds trigger |

### Reported SOSP 2017 Gains

- **Write Throughput**: **3x-6.7x** higher write throughput than RocksDB on write-intensive benchmarks.
- **Write Amplification**: **2.4x-3x** lower write amplification compared to RocksDB, improving SSD endurance and serving as a high-throughput backend for MongoDB.

## 3. Empirical Trade-Offs and Tail-Latency Caveats (USENIX ATC 2019 Evaluation)

Independent tail-latency evaluation (SILK, Balmau et al., USENIX ATC 2019) highlights critical operational trade-offs of FLSM's deferred compaction:

- **Deferred Compaction Spikes**: Postponing compaction keeps 99th-percentile latency low initially, but when the number of guards/SSTables hits the highest-level compaction threshold, all background threads become saturated, stalling lower-level pushes and client operations until compaction completes.
- **Memory & Read Overhead**: Allowing overlapping SSTables per guard increases memory overhead (metadata/filters) and requires probing multiple SSTables per guard on point lookups and range scans.

## 4. Primary Sources

- [SOSP 2017 Slides: PebblesDB -- Building Key-Value Stores using Fragmented Log-Structured Merge Trees](https://www.sigops.org/s/conferences/sosp/2017/slides/pebblesdb-sosp17-slides.pdf)
- [USENIX ATC 2019: SILK -- Preventing Latency Spikes in Log-Structured Merge Key-Value Stores](https://files.usenix.org/s3fs-public/cdn/atc19-balmau.pdf)
