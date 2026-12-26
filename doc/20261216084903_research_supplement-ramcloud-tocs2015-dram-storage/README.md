# The RAMCloud Storage System (Ousterhout et al., ACM TOCS 2015)

- **Batch**: `21513-b243` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A322`-`A324`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Core Architecture and Latency Targets

John Ousterhout et al. (_ACM Transactions on Computer Systems_, Vol. 33, No. 3, Article 7, August 2015) designed RAMCloud to provide durable, large-scale (1 PB+) key-value storage where **all primary data resides in DRAM at all times** across thousands of commodity servers.

- **Kernel-bypass networking**: RAMCloud uses a polling-based RPC transport bypassing the OS kernel to talk directly to NICs, achieving **under 5 microseconds** for small-object remote reads and **~13.5 microseconds** for durable small-object writes.
- **No online DRAM replication**: Rather than paying 3x DRAM cost for live in-memory replicas, RAMCloud keeps a single primary copy in master DRAM and replicates append-only log segments asynchronously/synchronously to secondary storage (disk/flash) on remote backup servers, relying on **1 to 2 second crash recovery** for high availability.

## 2. Unified Log-Structured Memory and Two-Level Cleaning

RAMCloud applies a uniform log-structured format (inspired by LFS) to **both** master DRAM and backup secondary storage:

1. **Append-only master log**: Each master server appends objects, tombstones, and metadata into fixed-size segments in DRAM; a hash table maps keys to their current log offset.
2. **Buffered segment replication**: On a write, the master appends to its in-memory head segment and replicates the write to the in-memory buffers of remote backup servers (which flush segments sequentially to disk/flash).
3. **Two-level cleaning**: To sustain high DRAM utilization (80--90%) without exhausting disk bandwidth on backups, RAMCloud separates **in-memory compaction** (defragmenting individual DRAM segments without touching disk backups) from **combined disk-and-memory cleaning** (reclaiming dead space on both DRAM and backup storage). This two-level policy improves write throughput by up to 6x at high memory utilization.

## 3. Fast Cluster-Wide Parallel Crash Recovery

When a master server crashes, RAMCloud avoids single-node recovery bottlenecks by scattering backup segments across hundreds of backup servers and partitioning the crashed master's tablets across dozens of recovery masters simultaneously:

1. **Detection and coordination**: A coordinator detects failure, marks the crashed master dead, and partitions its tablets among multiple healthy recovery masters.
2. **Parallel disk read and replay**: Hundreds of backup servers read the crashed master's log segments from disk in parallel, filter records by tablet partition, and stream them concurrently over the network to the assigned recovery masters.
3. **Scale-out recovery**: Because both disk I/O (backups) and log replay (recovery masters) scale with cluster size, recovery of tens of gigabytes of DRAM completes in **1 to 2 seconds**, bounding outage duration without 3x DRAM overhead.

## 4. Sources

- John Ousterhout et al., _The RAMCloud Storage System_, ACM TOCS 33(3), August 2015: https://web.stanford.edu/~ouster/cgi-bin/papers/ramcloud-tocs.pdf
- Semantic Scholar Record (DOI `10.1145/2806887`): https://www.semanticscholar.org/paper/The-RAMCloud-Storage-System-Ousterhout-Gopalan/a1e8f00a6626cd7fd6bb4140fd30741b10fddef2
  John Ousterhout et al. (_ACM Transactions on Computer Systems_, Vol. 33, No. 3, Article 7, August 2015) designed RAMCloud to provide durable, large-scale (1 PB+) key-value storage where **all primary data resides in DRAM at all times** across thousands of commodity servers.
- John Ousterhout et al., _The RAMCloud Storage System_, ACM TOCS 33(3), August 2015: https://web.stanford.edu/~ouster/cgi-bin/papers/ramcloud-tocs.pdf
