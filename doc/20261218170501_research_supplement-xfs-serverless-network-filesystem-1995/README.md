# Research Supplement: xFS Serverless Network File Systems (1995)

- **Batch**: `21513-b356` (`code-producer-seat`)
- **Track / Cells**: Track A (`A472`-`A474`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: T. E. Anderson, M. D. Dahlin, J. M. Neefe, D. A. Patterson, D. S. Roselli, and R. Y. Wang, _Serverless Network File Systems_, SOSP 1995 / ACM TOCS 1996 -- https://dl.acm.org/doi/10.1145/224056.224066

## 1. Serverless Architecture and Distributed Roles (A472)

Berkeley's **xFS** ("serverless" network file system) eliminates the central file server bottleneck by distributing storage, metadata management, and cache coherence across all cooperating workstations on a high-speed switched LAN:

- **Four Cooperating Roles (Any Machine Can Play Any Role)**:
  1. **Clients**: Perform file system operations, buffer dirty writes in local memory, and participate in cooperative caching.
  2. **Storage Servers**: Store log-structured stripe fragments on local disks and compute/store parity fragments for software RAID across the cluster.
  3. **Metadata Managers**: Maintain dynamic mappings from file index numbers to disk locations (`imap`) and track which clients cache each block (`cache_set`) for token-based cache coherence.
  4. **Cleaner**: Reclaims fragmented log segments across distributed storage servers using distributed segment utilization summaries.
- **Dynamic Manager Map**: A small globally replicated **Manager Map** hashes file index numbers to their responsible metadata manager, allowing metadata management to scale horizontally and rebalance when nodes join or fail.

## 2. Software RAID Log Striping and Cooperative Caching (A473)

xFS combines **Log-Structured File System (LFS)** write batching with **Zebra-style software RAID** and **peer-to-peer cooperative caching**:

- **Log-Based Network Striping**: Each client buffers writes into a local append-only log, groups full stripe segments in memory, computes parity, and writes fragments in parallel across a **stripe group** of storage servers -- avoiding small-write parity read-modify-write penalties.
- **Cooperative Caching**: On a local cache miss, a client asks the file's metadata manager for the block's location. If another client caches that block in RAM, the manager forwards the request directly to the peer client (3-hop network RAM hit) instead of reading from disk, turning aggregate cluster memory into a shared global cache.
- **Token-Based Write Ownership**: Before modifying a block, a client acquires a write ownership token from the manager, which invalidates all read-only copies on other clients; on subsequent reads by peers, the manager recalls or downgrades the writer's token.

## 3. Fault Tolerance, Recovery, and Spec-Gen Invariants (A474)

- **Crash Recovery**: Because data and metadata (`imap` checkpoints) are written to parity-protected logs across storage servers, loss of a single storage server is recovered via RAID parity reconstruction, and loss of a metadata manager is recovered by reassigning its Manager Map entries and replaying log segments.
- **Distributed Filesystem Test Targets**:
  1. Verify write-token acquisition invalidates all stale peer read caches before the writer's update becomes visible to subsequent readers.
  2. Verify a cooperative cache read hit serves data directly from a peer client's RAM when the manager's `cache_set` is non-empty, falling back to storage servers only when uncached.
  3. Verify single storage-server failure during a stripe read reconstructs the missing fragment from remaining data + parity fragments in the stripe group.
  4. Verify Manager Map reconfiguration preserves `imap` lookup consistency without losing committed log segments.
- **Primary Source**: T. E. Anderson, M. D. Dahlin, J. M. Neefe, D. A. Patterson, D. S. Roselli, and R. Y. Wang, _Serverless Network File Systems_, SOSP 1995 / ACM TOCS 1996 -- https://dl.acm.org/doi/10.1145/224056.224066
