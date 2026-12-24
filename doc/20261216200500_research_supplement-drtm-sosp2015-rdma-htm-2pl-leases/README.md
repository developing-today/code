# DrTM (SOSP 2015 / ACM TOCS 2017): Fast In-Memory Transaction Processing Using RDMA and HTM

- **Track / Cells**: Track A (`A352`-`A354`)
- **Batch**: `21513-b266`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

DrTM (Wei, Shi, Chen, Chen, and Chen; IPADS, Shanghai Jiao Tong University; SOSP 2015 and extended ACM TOCS 2017) is a distributed in-memory transaction processing system that combines two hardware features -- Intel Restricted Transactional Memory (RTM, a form of Hardware Transactional Memory or HTM) and one-sided Remote Direct Memory Access (RDMA) -- to achieve high throughput with strict serializability.

Traditional distributed in-memory databases either pay software concurrency-control overhead (locking, validation, and timestamp maintenance) on every local record access or accept weaker isolation. DrTM observes that HTM can execute local memory reads and writes atomically with hardware conflict detection at L1 cache granularity, while one-sided RDMA can bypass remote CPUs to acquire distributed locks and fetch remote records.

## Core Design Challenge: HTM Cannot Perform I/O

Intel RTM aborts any hardware transaction that executes a system call, I/O instruction, or network doorbell ring. Consequently, a transaction cannot issue RDMA operations from inside an HTM region. DrTM resolves this incompatibility by decoupling cross-machine concurrency control from single-node HTM execution:

1. **Cross-Machine 2PL Before HTM Entry**: A transaction first acquires all required remote exclusive or shared locks using one-sided RDMA atomic Compare-And-Swap (`RDMA_CAS`) and fetches remote records via one-sided `RDMA_READ` outside of HTM.
2. **Single-Node HTM Execution**: Once remote data is staged locally and remote locks are held, local execution runs inside an Intel RTM transaction (`XBEGIN` / `XEND`). Local concurrent transactions detect conflicts automatically through the CPU cache coherence protocol.
3. **Commit and Remote Write-Back**: After the local HTM region commits, DrTM writes modified remote records back via one-sided `RDMA_WRITE` and releases remote locks.

Because remote locks remain held across the HTM commit point and local conflicts are serialized by HTM, the combination preserves global serializability without requiring remote CPUs to execute transaction-level concurrency control.

## Lease-Based Shared Locks for Read-Read Sharing

Standard exclusive RDMA CAS locks serialize concurrent readers of hot remote records. DrTM introduces **lease-based shared locks** built on loosely synchronized clocks:

- A reader acquires a time-bounded shared lease on a remote record via one-sided RDMA atomic operations, allowing multiple concurrent readers across machines to proceed without blocking one another.
- A writer attempting to acquire an exclusive lock checks whether the existing lease timestamp has expired. If the lease is still active, the writer waits or aborts rather than violating serializability.
- Lease expiration bounds the stall window even if a remote reader crashes, avoiding indefinite lock-holder blocking.

## Transaction Chopping and HTM Working-Set Bounds

HTM transactions abort whenever their read/write footprint exceeds L1 cache capacity or suffers associativity evictions. DrTM applies **optimized transaction chopping** to decompose long or wide transactions into smaller sub-transactions whose working sets fit comfortably inside HTM cache limits while preserving equivalence to serial execution.

## HTM- and RDMA-Friendly Hash Table with Location Caching

Pointer-chasing hash tables inflate HTM read sets and require multiple RDMA round trips per remote lookup:

- **Cluster-Chained Hash Table**: DrTM organizes hash buckets into fixed-size clusters of contiguous slots so both HTM and one-sided RDMA can inspect a bucket with minimal cache lines and a single `RDMA_READ`.
- **Location-Based Caching**: Clients cache the remote memory address (slot offset) of recently accessed keys. Subsequent lookups attempt a direct one-sided `RDMA_READ` to the cached address and validate the key tag in the returned payload, falling back to full bucket traversal only on a tag mismatch or relocation.

## Durability and Fallback Handling

- **Cooperative Logging with UPS Residual Power**: To provide ACID durability without placing synchronous disk flushes on the critical path, DrTM replicates redo/undo logs across remote nodes' memory via RDMA and relies on uninterruptible power supply (UPS) residual power to flush in-memory logs to persistent storage during power failures.
- **HTM Fallback and Deadlock/Livelock Prevention**: Hardware transactions that repeatedly abort (due to capacity overflow, contention, or interrupts) transition to a software fallback path that coordinates cleanly with concurrent HTM transactions so progress is guaranteed without livelock or distributed deadlock.

## Empirical Evaluation Highlights (SOSP 2015)

Evaluated on a 6-node cluster (each node equipped with two 10-core Intel Xeon processors supporting RTM and connected via InfiniBand RDMA):

- **TPC-C**: Over **5.52 million TPS**.
- **SmallBank**: Up to **138 million TPS**.

## Engineering Takeaways for Distributed Systems

- Pairing hardware transactional memory with one-sided RDMA requires strict phase separation so network I/O never occurs inside an HTM region.
- Lease-based shared locks over one-sided RDMA unlock read-heavy scalability without invoking remote CPUs, provided clock skew bounds are explicitly factored into lease durations.
- Memory layouts (cluster hashing and address caching) directly determine both HTM abort rates and RDMA round-trip counts.

## Primary Sources

- [DrTM: Fast In-Memory Transaction Processing Using RDMA and HTM (SOSP 2015 PDF)](https://sigops.org/s/conferences/sosp/2015/current/2015-Monterey/158-wei-online.pdf)
- [DrTM Extended Journal Version (ACM TOCS 2017 PDF)](https://ipads.sjtu.edu.cn/_media/publications/drtm_tocs17.pdf)
