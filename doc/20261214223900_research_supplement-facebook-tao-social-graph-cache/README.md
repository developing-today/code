# Research Supplement: Facebook TAO (USENIX ATC 2013) -- Distributed Social Graph Cache

- **Batch**: `21513-b178` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A235`-`A237`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Nathan Bronson et al., [_"TAO: Facebook's Distributed Data Store for the Social Graph"_ (USENIX ATC '13, pp. 49-60)](https://files.usenix.org/s3fs-public/cdn/atc13-bronson.pdf), alongside [Paper Insights: Facebook TAO](https://pi.skgupta.io/2025/01/paper-insights-facebook-tao.html), focusing on its graph data model, two-tier write-through caching architecture, and multi-region invalidation design.

## 2. Social Graph Data Model & Workload Profile (`A235`)

- **Scale and read dominance**: TAO serves roughly 1 billion reads/sec and millions of writes/sec across petabytes of data, with a workload of approximately **99.8% reads** (`obj_get`, `assoc_get`, `assoc_range`, `assoc_time_range`, `assoc_count`) and **0.2% writes**.
- **Objects and associations**:
  - **Objects**: Typed nodes identified by globally unique 64-bit IDs with key-value payloads.
  - **Associations**: Timestamped directed edges `(id1, atype, id2, time, k->v)` indexed in reverse chronological order for fast time-range pagination.
  - **Non-atomic inverse edges**: Bidirectional relationships are stored as two separate associations; TAO does not provide atomic multi-edge transactions or compare-and-set, relying on an asynchronous repair job to clean up hanging forward edges after partial failures.

## 3. Two-Tier Write-Through Cache Over Sharded MySQL (`A236`)

- **Follower and leader tiers**: Web servers send reads to a local **follower cache tier** (customized `memcached` tuned for ~20% higher item density). Follower misses and all writes are forwarded to a **leader cache tier** responsible for coordinating access to the backing **MySQL** shard.
- **Logical sharding by `id1`**: Objects and associations live in separate MySQL tables partitioned into logical shards keyed by `id1`, allowing an association list for a given source node to be served from a single shard.
- **Read-your-writes in normal operation**: Routing a user's requests consistently to the same follower tier and writing through the leader provides practical read-your-writes consistency under normal operation while favoring availability and low latency over linearizability.

## 4. Multi-Region Replication & Invalidation (`A237`)

- **Replication-stream invalidation**: In multi-region deployments, writes route to the master region's leader and MySQL shard. Rather than invalidating remote caches asynchronously out-of-band (which could race ahead of database replication and repopulate stale data), TAO embeds cache invalidation and refill messages directly inside the **MySQL replication stream**.
- **Ordering guarantee**: A slave region's leader invalidates or refills its follower caches only _after_ the corresponding transaction has replicated to the slave MySQL database, preventing stale read-through refills.

## 5. Actionable Engineering Takeaways

1. **Separate follower and leader cache tiers to bound database fan-in**: Letting followers absorb thundering herds while leaders serialize writes per shard protects backing OLTP databases.
2. **Tie cross-region cache invalidations to the database replication stream**: Piggybacking invalidation/refill events on WAL/binlog replication eliminates the classic race where a follower refills stale data before the replica catches up.
3. **Design graph schemas around dominant access patterns**: Modeling associations as `(id1, atype, id2, time)` sharded by `id1` turns hot feed and timeline queries into single-shard range reads.

## 6. References

- [USENIX ATC '13: TAO: Facebook's Distributed Data Store for the Social Graph (Bronson et al.)](https://files.usenix.org/s3fs-public/cdn/atc13-bronson.pdf)
- [Paper Insights: Facebook TAO](https://pi.skgupta.io/2025/01/paper-insights-facebook-tao.html)
  This supplement synthesizes Nathan Bronson et al., [_"TAO: Facebook's Distributed Data Store for the Social Graph"_ (USENIX ATC '13, pp. 49-60)](https://files.usenix.org/s3fs-public/cdn/atc13-bronson.pdf), alongside [Paper Insights: Facebook TAO](https://pi.skgupta.io/2025/01/paper-insights-facebook-tao.html), focusing on its graph data model, two-tier write-through caching architecture, and multi-region invalidation design.
- **Ordering guarantee**: A slave region's leader invalidates or refills its follower caches only _after_ the corresponding transaction has replicated to the slave MySQL database, preventing stale read-through refills.
