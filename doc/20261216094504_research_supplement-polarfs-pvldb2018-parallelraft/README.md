# PolarFS: Ultra-Low Latency Distributed File System and ParallelRaft (PVLDB 2018)

- **Batch**: `21513-b245` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A325`-`A327`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Shared-Storage Cloud Database Architecture

Wei Cao et al. (_PVLDB_, Vol. 11, No. 12, 2018) designed **PolarFS** at Alibaba as the decoupled shared-storage distributed file system underneath **POLARDB**. In this architecture, a single Primary database node and multiple Read-Only (RO) compute nodes share the exact same redo log and data files over PolarFS rather than maintaining local storage copies.

PolarFS provides three critical database guarantees over shared storage:

1. **Metadata synchronization**: File creation, deletion, expansion, and truncation on the Primary are synchronized to RO nodes.
2. **Serialized concurrent metadata updates**: Concurrent metadata modifications are serialized so all compute nodes observe a consistent file system view.
3. **Split-brain fencing**: Under network partitions where multiple compute nodes attempt to act as Primary, PolarFS serves writes exclusively from the true Primary to prevent corruption.

## 2. Two-Layer Design and Userspace RDMA/NVMe Data Plane

- **Storage layer (Volume -> Chunk -> Block)**: Each database instance mounts a randomly accessible, 512-byte-aligned volume where single-chunk I/O requests execute atomically. Volumes are sharded across ChunkServers in **10 GB chunks**, each further subdivided into **64 KB thin-provisioned blocks** (163,840 blocks per chunk) allocated on demand. `PolarCtrl` manages ChunkServer membership, liveness, and placement.
- **Userspace POSIX-like I/O stack**: Conventional kernel filesystems (`ext4`/`XFS`) incur heavy kernel-crossing and locking overhead on RDMA NICs and NVMe SSDs. PolarFS keeps both networking (RDMA) and storage I/O (NVMe/SPDK) in user space with a lock-free, zero-copy DMA data plane to eliminate context switches on the critical I/O path.

## 3. ParallelRaft: Relaxing Strict Log Ordering for Storage I/O

Standard Raft enforces strict sequential log acknowledgment, commit, and state-machine application -- creating head-of-line blocking when concurrent database I/Os target disjoint disk blocks. **ParallelRaft** modifies Raft specifically for block-storage semantics:

- **Out-of-order ack, commit, and apply**: Non-conflicting concurrent I/O log entries targeting disjoint LBA ranges can be acknowledged, committed, and applied to ChunkServers out of order, unlocking full NVMe/RDMA parallelism.
- **Conflict-preserving recovery**: During leader failover, ParallelRaft tracks a lookbehind buffer of potentially uncommitted/out-of-order entries and resolves overlapping block ranges deterministically so committed writes are never lost or reordered against conflicting writes.

## 4. Sources

- Wei Cao et al., _PolarFS: An Ultra-low Latency and Failure Resilient Distributed File System for Shared Storage Cloud Database_, PVLDB 11(12), 2018: https://www.vldb.org/pvldb/vol11/p1849-cao.pdf
- PolarFS Architecture Overview: https://medium.com/hackernoon/alibaba-unveils-new-distributed-file-system-6bade3ad0413
  Wei Cao et al. (_PVLDB_, Vol. 11, No. 12, 2018) designed **PolarFS** at Alibaba as the decoupled shared-storage distributed file system underneath **POLARDB**. In this architecture, a single Primary database node and multiple Read-Only (RO) compute nodes share the exact same redo log and data files over PolarFS rather than maintaining local storage copies.
- Wei Cao et al., _PolarFS: An Ultra-low Latency and Failure Resilient Distributed File System for Shared Storage Cloud Database_, PVLDB 11(12), 2018: https://www.vldb.org/pvldb/vol11/p1849-cao.pdf
