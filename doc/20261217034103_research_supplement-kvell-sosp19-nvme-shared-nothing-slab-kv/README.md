# Research Supplement: KVell (SOSP 2019) -- Shared-Nothing NVMe Key-Value Store

- **Batch**: `21513-b281` (`Track A`, cells `A373`-`A375`)
- **Primary Source**: Baptiste Lepers, Oana Balmau, Karan Gupta, and Willy Zwaenepoel, _KVell: the Design and Implementation of a Fast Persistent Key-Value Store_, ACM SOSP 2019 (`https://github.com/BLepers/KVell`, `sosp19-final40.pdf`; comparative analysis in IEEE TC 2023/2025 `https://www.computer.org/csdl/journal/tc/2023/10/10145832/1NMANJZsugo` and `https://www.computer.org/csdl/journal/tc/2025/12/11150565/29IgIOCOrRK`)
- **Scope**: Additive, docs-only storage-engine reference covering KVell's CPU-first NVMe architecture: shared-nothing partitioning, unsorted slab-based in-place storage, in-memory indexing, and batched asynchronous I/O.

## 1. Motivation: CPU-Bound LSM-Trees on Fast NVMe SSDs

Traditional LSM-tree stores optimize for sequential writes on slow HDDs/SATA SSDs by sorting immutable SSTables on disk and running continuous background compactions. On modern NVMe SSDs -- where random I/O throughput approaches sequential bandwidth -- sorting and compaction make the **CPU** the primary bottleneck while inducing throughput oscillations.

KVell inverts the LSM design trade-off for fast NVMe devices by eliminating background compaction entirely and shifting ordering into DRAM.

## 2. Core Architectural Components

| Component                | Design Choice in KVell                                                                                                               | Trade-Off vs. LSM-Tree                                                                                                  |
| :----------------------- | :----------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------- |
| Partitioning & threading | Shared-nothing worker threads (`slabworker`), each owning a disjoint shard of keys, its own in-memory index, and its own slab files. | Eliminates cross-core lock contention; avoids shared global index synchronization.                                      |
| Indexing                 | Full in-memory index (e.g., B-tree / ART / red-black tree) mapping every key directly to its on-disk slab page and offset.           | Eliminates on-disk index lookups and bloom filters, at the cost of DRAM proportional to key count.                      |
| On-disk storage          | Unsorted, size-classed slab files updated **in place** at 4 KB page granularity.                                                     | Zero background compaction and <2% throughput fluctuation, at the cost of higher write amplification for small updates. |
| I/O execution            | Batched asynchronous I/O (`libaio` via `ioengine.c`) plus custom in-process page cache (`pagecache.c`).                              | Amortizes syscall/submission overhead across request batches (e.g., batch size 64) to saturate NVMe queues.             |

## 3. Performance Characteristics and Known Limits

- **Predictable steady-state throughput**: With no background compaction or garbage-collection storms, KVell sustains stable write throughput (under 2% second-to-second fluctuation in comparative evaluations).
- **Small-item I/O amplification & syscall overhead**: In-place 4 KB page writes amplify I/O for small skewed updates compared to log-structured batching, and `libaio` busy-polling becomes a bottleneck as item sizes grow and page-cache hit rates drop (motivating later SPDK/coroutine engines such as Limon and StageWise).
- **Memory footprint**: Keeping all keys and disk locations resident in DRAM constrains KVell to deployments where RAM can comfortably hold the full key index.

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It summarizes published SOSP 2019 KVell design trade-offs for storage-engine architecture research without modifying repository code or claiming compiled verification.

- **Primary Source**: Baptiste Lepers, Oana Balmau, Karan Gupta, and Willy Zwaenepoel, _KVell: the Design and Implementation of a Fast Persistent Key-Value Store_, ACM SOSP 2019 (`https://github.com/BLepers/KVell`, `sosp19-final40.pdf`; comparative analysis in IEEE TC 2023/2025 `https://www.computer.org/csdl/journal/tc/2023/10/10145832/1NMANJZsugo` and `https://www.computer.org/csdl/journal/tc/2025/12/11150565/29IgIOCOrRK`)
  | Component | Design Choice in KVell | Trade-Off vs. LSM-Tree |
  | :--- | :--- | :--- |
  | Partitioning & threading | Shared-nothing worker threads (`slabworker`), each owning a disjoint shard of keys, its own in-memory index, and its own slab files. | Eliminates cross-core lock contention; avoids shared global index synchronization. |
  | Indexing | Full in-memory index (e.g., B-tree / ART / red-black tree) mapping every key directly to its on-disk slab page and offset. | Eliminates on-disk index lookups and bloom filters, at the cost of DRAM proportional to key count. |
  | On-disk storage | Unsorted, size-classed slab files updated **in place** at 4 KB page granularity. | Zero background compaction and <2% throughput fluctuation, at the cost of higher write amplification for small updates. |
  | I/O execution | Batched asynchronous I/O (`libaio` via `ioengine.c`) plus custom in-process page cache (`pagecache.c`). | Amortizes syscall/submission overhead across request batches (e.g., batch size 64) to saturate NVMe queues. |
