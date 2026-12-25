# Research Supplement: GPFS -- A Shared-Disk File System for Large Computing Clusters (Schmuck & Haskin, FAST 2002)

- **Batch**: `21513-b353` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A469`-`A471`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: F. Schmuck and R. Haskin, _GPFS: A Shared-Disk File System for Large Computing Clusters_, Proceedings of the 1st USENIX Conference on File and Storage Technologies (FAST '02), January 2002 -- https://www.usenix.org/conference/fast-02/gpfs-shared-disk-file-system-large-computing-clusters

## 1. Shared-Disk Striping and Symmetric Architecture (A469)

IBM's General Parallel File System (GPFS, later Spectrum Scale) was designed for high-performance computing (HPC) clusters requiring strict POSIX semantics alongside multi-GB/s parallel throughput to a single shared file from hundreds of compute nodes:

1. **Shared-Disk SAN / Virtual Shared Disk Model**:
   - Every cluster node has direct block-level access to a common pool of disks over a Storage Area Network (SAN) or switching fabric, avoiding centralized file-server data-path bottlenecks.
   - Files are **wide-striped** across all disks in large blocks (default 256 KB to several MB) so sequential and strided parallel reads/writes saturate aggregate disk bandwidth.
2. **Distributed Metadata Management (Metanode)**:
   - Instead of routing all metadata updates through a single global metadata server, GPFS elects one **metanode** dynamically per open file. The metanode coordinates inode updates (size, timestamps, indirect block allocation), distributing metadata load evenly across the cluster as different files are opened.

## 2. Distributed Byte-Range Locking and Token Protocol (A470)

To preserve full POSIX cache coherence when hundreds of nodes write concurrently to disjoint byte ranges of the same file (a dominant MPI-IO checkpoint pattern):

- **Two-Layer Lock Architecture**:
  - A centralized **token manager** grants lock **tokens** (node-level permissions) and resolves conflicts, while each node runs a **local lock manager** that grants/releases POSIX locks locally with zero network RPCs as long as the node holds the required token.
- **Byte-Range Lock Negotiation (Split-on-Conflict)**:
  - The first node writing to a file acquires a whole-file `[0, infinity)` write token.
  - When a second node writes at offset `X`, the token manager revokes only the conflicting sub-range, splitting the first node's token at `X` (e.g., `[0, X-1]` vs. `[X, infinity)`) so subsequent non-overlapping strided writes proceed in parallel without lock ping-pong.
- **Data Shipping Fallback**:
  - When multiple nodes write to different byte ranges within the **same filesystem block** (fine-grained sharing), GPFS switches that file to **data shipping** mode: each block is assigned to a single home node via round-robin, and other nodes ship dirty sub-block updates to the home node instead of thrashing block-level lock tokens.

## 3. Write-Ahead Logging, Node Failure Recovery, and Spec-Gen Invariants (A471)

- **Per-Node Shared-Disk Metadata Logs**: Each node maintains its own write-ahead metadata log on shared storage. On node crash (detected via cluster group services / heartbeat), a surviving node replays the crashed node's log, fences the failed node from disk writes, and releases its held lock tokens without taking the filesystem offline.
- **Shared-Disk & Lock-Protocol Test Targets**:
  1. Verify two nodes writing to disjoint 1 MB byte ranges of the same file split the `[0, infinity)` token cleanly and sustain concurrent writes without token revocation loops.
  2. Verify fine-grained concurrent writes to different offsets inside the same block trigger data-shipping coordination without corrupting adjacent bytes.
  3. Verify local lock acquisition on a node already holding the covering token completes without contacting the token manager.
  4. Verify simulated crash of a node holding a write token triggers disk fencing, log replay by a surviving node, and clean token recovery.
- **Primary Source**: F. Schmuck and R. Haskin, _GPFS: A Shared-Disk File System for Large Computing Clusters_, Proceedings of the 1st USENIX Conference on File and Storage Technologies (FAST '02), January 2002 -- https://www.usenix.org/conference/fast-02/gpfs-shared-disk-file-system-large-computing-clusters
