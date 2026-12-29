# Research Supplement: Facebook TAO -- Distributed Data Store for the Social Graph (USENIX ATC 2013)

- **Batch**: `21513-b133` (`code-producer-seat`)
- **Track / Cells**: Track A (`A175`-`A177`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the graph-specific data model, hierarchical write-through caching architecture, and consistency-vs-availability trade-offs from [Bronson et al., "TAO: Facebook's Distributed Data Store for the Social Graph" (USENIX ATC '13)](https://www.usenix.org/conference/atc13/technical-sessions/presentation/bronson) ([PDF](https://files.usenix.org/s3fs-public/cdn/atc13-bronson.pdf)).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Constrained Graph Data Model & Workload Profile

- **Objects and Associations**: Rather than exposing a general-purpose SQL or raw key-value look-aside interface (as in earlier memcache deployments), TAO narrows the API to typed graph **objects** (vertices identified by 64-bit IDs) and directed, timestamped **associations** (edges `(id1, atype, id2)` with inverse-edge support and range/count queries).
- **Read-Dominated Scale**: Deployed across thousands of machines serving many petabytes of data, TAO processes on the order of **one billion reads per second** and **millions of writes per second**. Constraining the API to graph-shaped queries lets the cache tier serve association lists, counts, and negative lookups directly without round-trips to the backing store.

### 2.2 Hierarchical Caching & Relaxed Consistency

- **Replacing Look-Aside Memcache with Graph-Aware Write-Through Tiers**: TAO organizes caches hierarchically (follower tiers serving client reads, backed by a leader tier per shard that serializes writes to sharded MySQL databases and fans out cache invalidations/refills asynchronously).
- **Availability and Latency Over Strict Linearizability**: By favoring relaxed eventual consistency across geographic regions while preserving read-your-writes within a local tier and serializing mutations through the shard leader, TAO absorbs massive fan-out social-graph reads and shields MySQL shards from thundering-herd cache misses.

## 3. Architecture & Operational Guardrails

| Hazard                                              | Root Cause                                                                          | Guardrail                                                                                                      |
| --------------------------------------------------- | ----------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| Cache stampede / thundering herd on hot graph nodes | Look-aside caches allowing concurrent misses to hit the backing database directly   | Use a write-through, leader-serialized cache tier that coalesces misses and serves edge lists/counts natively  |
| Stale cross-region reads after write                | Asynchronous invalidation/replication across geographically distributed cache tiers | Route consistency-sensitive workflows to the master/leader region or enforce explicit version/timestamp checks |
| Over-generalized cache API limiting hit rates       | Storing raw serialized blobs that force full-list reloads on single-edge mutations  | Model domain access patterns (objects, edges, counts, time-ordered ranges) directly in the cache API           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [TAO: Facebook's Distributed Data Store for the Social Graph -- USENIX ATC '13](https://www.usenix.org/conference/atc13/technical-sessions/presentation/bronson)
- [TAO: Facebook's Distributed Data Store for the Social Graph (PDF) -- USENIX](https://files.usenix.org/s3fs-public/cdn/atc13-bronson.pdf)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Cache stampede / thundering herd on hot graph nodes | Look-aside caches allowing concurrent misses to hit the backing database directly | Use a write-through, leader-serialized cache tier that coalesces misses and serves edge lists/counts natively |
  | Stale cross-region reads after write | Asynchronous invalidation/replication across geographically distributed cache tiers | Route consistency-sensitive workflows to the master/leader region or enforce explicit version/timestamp checks |
  | Over-generalized cache API limiting hit rates | Storing raw serialized blobs that force full-list reloads on single-edge mutations | Model domain access patterns (objects, edges, counts, time-ordered ranges) directly in the cache API |
