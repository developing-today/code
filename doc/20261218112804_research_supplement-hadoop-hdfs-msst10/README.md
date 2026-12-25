# Research Supplement: The Hadoop Distributed File System (MSST 2010)

- Track / Cells: Track A (A457-A459)
- Batch: 21513-b344 (`code-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [Konstantin Shvachko, Hairong Kuang, Sanjay Radia, Robert Chansler -- The Hadoop Distributed File System (IEEE MSST 2010)](https://pages.cs.wisc.edu/~akella/CS838/F15/838-CloudPapers/hdfs.pdf)

## Architecture Overview

HDFS is designed to store very large datasets reliably across thousands of commodity servers that co-locate directly attached storage with compute tasks (such as MapReduce), streaming data at high bandwidth (validated at 25 PB scale at Yahoo!).

- **NameNode**: Maintains the hierarchical file system namespace (files and directories as inodes recording permissions, modification/access times, and namespace/disk-space quotas).
- **DataNodes**: Store block replicas on local storage and send periodic heartbeats and block reports to the NameNode. The NameNode piggybacks instructions on heartbeat replies to replicate blocks, delete local replicas, re-register/shut down, or send an immediate block report.
- **Data locality API**: HDFS exposes block replica locations to applications so compute frameworks can schedule tasks onto nodes holding the data, and allows applications to specify per-file replication factors.

## Persistence, Checkpointing, and Write Leases

- **Image (Checkpoint) and Journal**: Persistent namespace metadata is stored on disk as a **checkpoint** (namespace image) plus a write-ahead commit log (**journal**). On restart, the NameNode loads the checkpoint and replays the journal. Block replica locations are reconstructed dynamically from DataNode block reports rather than stored in the persistent checkpoint.
- **Checkpoint merging**: A checkpointing node downloads the current checkpoint and journal from the NameNode, merges them locally, and uploads the new checkpoint to bound restart replay time.
- **Single-writer, multiple-reader model**: A client opening a file for writing acquires a **lease** from the NameNode and periodically renews it via heartbeats until file close revokes the lease. For each block, the NameNode returns a list of DataNodes, and the client pipelines writes across those DataNodes, which confirm replica creation back to the NameNode.

## Replication Management and Decommissioning

- When DataNode block reports reveal under-replicated or over-replicated blocks, the NameNode schedules replication to restore the target factor or selects excess replicas for removal.
- During node decommissioning, the NameNode replicates all blocks hosted on the target DataNode to other DataNodes; only once all replicas are safely copied does the node enter the decommissioned state for safe removal.

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `c177cd0555ccf858bf90f8b4698625de82cf602d`.
