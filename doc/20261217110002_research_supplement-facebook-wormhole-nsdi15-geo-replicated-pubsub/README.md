# Facebook Wormhole (NSDI '15): Reliable Pub-Sub for Geo-Replicated Services

- **Batch**: `21513-b295` (`Track A`, cells `A391`-`A393`)
- **Primary Source**:
  - [NSDI '15 Technical Sessions -- Wormhole: Reliable Pub-Sub to Support Geo-replicated Internet Services](https://www.usenix.org/conference/nsdi15/technical-sessions) (Y. Sharma et al., Facebook / Cornell University)

## 1. Architecture & Transaction-Log Tailing (A391)

Wormhole is Facebook's geo-replicated publish-subscribe system connecting heterogeneous source storage systems (such as MySQL) to downstream consumers including TAO, Graph Search, and Memcache invalidation pipelines:

- **Decoupled from write path**: Rather than interposing on application writes or requiring a separate custom pub-sub store, Wormhole publishers tail the underlying storage system's transaction logs and emit normalized update streams.
- **Production scale**: In production at NSDI '15 publication, Wormhole transferred over 35 GB/s in steady state (50 million messages/sec, or 5 trillion messages/day) across deployments, with bursts up to 200 GB/s during failure recovery.

## 2. Delivery Guarantees, Datamarkers, and Failover (A392)

- **At-least-once, in-order per shard**: Each `(shard, subscriber)` pair is tracked as an independent flow. Publishers periodically persist subscriber-acknowledged log positions (datamarkers) so recovering subscribers resume from their last confirmed checkpoint without missing updates.
- **Publisher failover & logical positions**: Subscribers can consume from a nearby replica publisher and fail over to secondary publishers if the primary fails; logical positions map identical updates across different replicas so failover does not lose stream alignment.
- **Subscriber-side filtering**: Subscribers register filters with publishers so only matching updates are transmitted over WAN links.

## 3. Operational Challenges & Recovery Storms (A393)

- **Cold-read recovery pressure**: In steady state, active flows read near the tail of the transaction log (hitting OS page cache); during simultaneous multi-subscriber recoveries, flows seek backward to older datamarkers and can create heavy disk I/O bursts (driving the 200 GB/s recovery peaks).
- **Engineering takeaways for `developing-today/code`**:
  - Prefer transaction-log tailing with explicit per-consumer checkpoints over periodic polling to eliminate stale-data vs. database-load trade-offs.
  - Design change-data-capture (CDC) and pub-sub fanout layers with logical monotonic positions across replicas and I/O throttling for lagging-consumer catch-up.

Refs #21513
Refs #18437
Refs #20785
