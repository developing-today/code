# Microsoft Windows Azure Storage (SOSP '11): Layered Stream Replication, Bit-Wise Identical Extents, and Dynamic RangePartitions

- **Track / Cells**: Track A (`A397`-`A399`)
- **Batch / Seat**: `21513-b299` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [Calder et al., Windows Azure Storage: A Highly Available Cloud Storage Service with Strong Consistency (SOSP '11 PDF)](https://www.sigops.org/s/conferences/sosp/2011/current/2011-Cascais/11-calder-online.pdf)
  - [Microsoft Azure Blog: SOSP Paper Summary](https://azure.microsoft.com/en-us/blog/sosp-paper-windows-azure-storage-a-highly-available-cloud-storage-service-with-strong-consistency/)

## 1. Global Namespace and Three-Layer Storage Stamp Architecture

Windows Azure Storage (WAS; Calder et al., SOSP '11) provides a single global partitioned namespace (routed via DNS) serving Blobs (files), Tables (structured entities), Queues (messages), and Drives with strong consistency and high availability. Each storage stamp is decomposed into three cleanly separated layers running on top of the Windows Azure Fabric Controller:

| Layer               | Responsibility                                                                     | Key Invariant                                                                                                                                                                             |
| ------------------- | ---------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Front-End (FE)**  | Stateless request authentication, authorization, and routing                       | Caches the `PartitionMap` to forward client operations directly to the owning Partition Server.                                                                                           |
| **Partition Layer** | Strong consistency, transactions, object indexing, and inter-stamp geo-replication | Splits each object index (Blob, Table, Queue) into dynamic `RangePartitions` at `PartitionKey` boundaries; each `RangePartition` is served by **exactly one** Partition Server at a time. |
| **Stream Layer**    | Append-only distributed file system storing immutable/appendable **extents**       | Replicates every extent 3x across fault and upgrade domains; checksums all stored data and re-replicates on disk/node/rack failure or checksum mismatch.                                  |

## 2. Bit-Wise Identical Extent Replication (Stream Layer)

A defining design decision of WAS is enforcing **bit-wise identical replicas** up to an extent's committed length so the Partition Layer can store direct `(extent, offset)` pointers and read safely from _any_ replica:

1. **Primary-Ordered Appends**: All appends to an open extent go to its designated Primary Extent Node (EN), which assigns the exact byte offset and forwards `(offset, data)` to the secondary ENs.
2. **In-Order Commit Acknowledgment**: The Primary acknowledges an append back to the client only once all replicas have durably written that offset **and** every preceding offset in the extent, advancing the extent's committed length monotonically.
3. **Fast MTTR via Random Placement**: Replicas are spread randomly across storage nodes in distinct fault and upgrade domains so failure recovery streams in parallel from many healthy nodes rather than bottlenecking on a single mirror pair.
4. **Stream Operations**: Supports open, close, delete, rename, append, random reads, and zero-copy stream concatenation for scalable metadata and compaction workflows.

## 3. Dynamic Load Balancing and Geo-Replication (Partition Layer)

- **Load-Driven RangePartition Splitting**: The Partition Master monitors traffic hot spots across the Blob, Table, and Queue internal Object Index Tables and dynamically splits hot key ranges into thousands of `RangePartitions` along `PartitionKey` boundaries, reassigning partitions across Partition Servers to absorb spikes.
- **Single-Owner Strong Consistency**: Because each `RangePartition` has a single active Partition Server writing sequentially to replicated Stream Layer logs and checkpoints, WAS delivers strong read-after-write consistency without cross-server distributed lock contention on the hot path.
- **Two-Tier Replication Split**: Intra-stamp replication is synchronous at the Stream Layer (protecting against disk/node/rack loss with zero data loss), while inter-stamp geo-replication is asynchronous at the Partition Layer (shipping transaction logs across regions for disaster recovery without adding WAN RTT to every write).
  | Layer | Responsibility | Key Invariant |
  | --- | --- | --- |
  | **Front-End (FE)** | Stateless request authentication, authorization, and routing | Caches the `PartitionMap` to forward client operations directly to the owning Partition Server. |
  | **Stream Layer** | Append-only distributed file system storing immutable/appendable **extents** | Replicates every extent 3x across fault and upgrade domains; checksums all stored data and re-replicates on disk/node/rack failure or checksum mismatch. |
  A defining design decision of WAS is enforcing **bit-wise identical replicas** up to an extent's committed length so the Partition Layer can store direct `(extent, offset)` pointers and read safely from _any_ replica:
