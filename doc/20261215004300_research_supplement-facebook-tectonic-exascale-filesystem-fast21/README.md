# Research Supplement: Facebook's Tectonic Filesystem (FAST 2021) -- Exascale Multitenant Storage

- **Batch**: `21513-b182` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A241`-`A243`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Satadru Pan et al., [_"Facebook's Tectonic Filesystem: Efficiency from Exascale"_ (USENIX FAST '21, pp. 217-231)](https://files.usenix.org/s3fs-public/cdn/fast21-pan.pdf), alongside [Tectonic Architecture Summary](https://sayedalesawy.hashnode.dev/facebooks-tectonic-filesystem-efficiency-from-exascale), examining how Tectonic consolidates diverse exabyte-scale tenants onto a single datacenter-local distributed filesystem.

## 2. Unifying Multitenant Storage & Per-Block Durability (`A241`)

- **Consolidating specialized silos**: Tectonic replaces a constellation of smaller specialized storage systems, serving roughly ten diverse tenants (including both exabyte-scale blob storage and data warehouse workloads) inside shared datacenter-local clusters resilient to host, rack, and power-domain failures (with geo-replication layered above by tenants).
- **Runtime-configurable APIs & per-block erasure coding**: Unlike HDFS's cluster-wide static policies, Tectonic APIs are configurable at runtime. Blocks are composed of chunks stored on hard-drive **Chunk Store** nodes and use **per-block durability** (including Reed-Solomon erasure coding) so each tenant tunes capacity, fault tolerance, and latency independently.

## 3. Fine-Grained Metadata Sharding on ZippyDB (`A242`)

- **Stateless services + sharded KV metadata**: Aside from the Chunk Store and Metadata Store, all Tectonic components (including background workers) are stateless.
- **ZippyDB backing**: Tectonic delegates filesystem metadata -- the Name layer (directory-to-file hierarchy) and block-to-chunk mappings -- to **ZippyDB**, a linearizable, fault-tolerant, sharded key-value store. Fine-grained metadata partitioning allows transparent shard movement across metadata nodes to eliminate hot spots at exabyte scale.

## 4. Resource Isolation via `TrafficGroup` & `TrafficClass` (`A243`)

- **Non-ephemeral vs ephemeral resources**: Tectonic separates slowly changing, non-revocable **non-ephemeral** resources (storage capacity) from bursty **ephemeral** resources (IOPS, network, CPU).
- **`TrafficGroup` and `TrafficClass` scheduling**: Each cluster supports roughly **50 `TrafficGroup`s**, each assigned to a **`TrafficClass`** so latency-sensitive interactive reads are isolated from large background warehouse scans while preserving predictable latency profiles across storage nodes.

## 5. Actionable Engineering Takeaways

1. **Decouple filesystem metadata into a horizontally sharded linearizable KV store**: Avoids single-NameNode bottlenecks when consolidating billions of files across tenants.
2. **Expose durability and erasure-coding parameters per block rather than per cluster**: Lets hot latency-sensitive workloads and cold archival warehouse tables share physical hardware efficiently.
3. **Enforce explicit `TrafficClass` QoS isolation on shared storage fleets**: Prevents batch analytics scans from starving tail latency on interactive blob reads.

## 6. References

- [USENIX FAST '21: Facebook's Tectonic Filesystem: Efficiency from Exascale (Pan et al.)](https://files.usenix.org/s3fs-public/cdn/fast21-pan.pdf)
- [Architecture Notes: Facebook's Tectonic Filesystem](https://sayedalesawy.hashnode.dev/facebooks-tectonic-filesystem-efficiency-from-exascale)
  This supplement synthesizes Satadru Pan et al., [_"Facebook's Tectonic Filesystem: Efficiency from Exascale"_ (USENIX FAST '21, pp. 217-231)](https://files.usenix.org/s3fs-public/cdn/fast21-pan.pdf), alongside [Tectonic Architecture Summary](https://sayedalesawy.hashnode.dev/facebooks-tectonic-filesystem-efficiency-from-exascale), examining how Tectonic consolidates diverse exabyte-scale tenants onto a single datacenter-local distributed filesystem.
