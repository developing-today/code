# Google Slicer: Auto-Sharding for Datacenter Applications (OSDI 2016)

- **Track / Cells**: Track A (`A265`, `A266`, `A267`)
- **Batch**: `21513-b200` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Control-Plane / Data-Plane Separation and API

Slicer (Adya et al., _OSDI 2016_) is Google's general-purpose auto-sharding service, handling 2--7M req/s in production across web front-ends, write-coalescing pipelines, and caches while cutting median resource usage by **63%** relative to static sharding:

- **Off-critical-path assignment**: Slicer decouples a **control plane** (Assigner) that monitors load hotspots and task health to compute key-range ("slice") assignments from a **data plane** that caches assignments locally and routes requests at low latency without consulting the Assigner per RPC.
- **Clerk & Slicelet interfaces**: Clients query the **Clerk** library (or transparent Stubby RPC / GFE proxy integration) to map a key to its assigned task addresses. Application servers link the **Slicelet** library, which receives assignment-change callbacks and transparently reports per-slice request rates (or custom load metrics such as CPU utilization) back to Slicer.
- **Consistency modes & fallback**: Slicer supports both **eventually consistent** mode (used by all production services in the paper, allowing brief overlapping assignments during rebalances) and **strong consistency** mode (requiring task/Slicer agreement). A deliberately simple, separate-codebase **Backup Distributor** serves assignments directly from backing storage to preserve availability if the primary control plane degrades.

## 2. Weighted-Move Load Balancing, Splitting, and Churn Budgets

Rather than relying on consistent hashing (which the authors found produced fragmented assignments and weaker load balance under skew), Slicer dynamically partitions the keyspace into contiguous **slices** and runs a multi-phase **weighted-move** algorithm:

1. **Failure & redundancy repair**: Immediately reassigns slices away from failed tasks and adjusts replication counts to satisfy configured redundancy constraints.
2. **Bounded-churn moves**: Iteratively picks highest-weight slice moves to reduce load imbalance until an empirically chosen **9% key churn budget** per round is exhausted.
3. **Hot-slice splitting & cold-slice merging**: Splits hot slices (at least 2x mean slice load while staying below 150 slices/task in aggregate) _without_ moving them immediately so finer-grained load measurements unlock better moves in the next round; merges cold slices when >50 slices/task exist, the merged load stays below mean slice load, max task load is not exceeded, and <=1% of the keyspace moves.
4. **Asymmetric key replication**: Replicates only hot key ranges across multiple tasks (rather than over-provisioning every shard), spreading skewed traffic while preserving key-granularity write coalescing.

## 3. Primary Sources

- Adya et al., _Slicer: Auto-Sharding for Datacenter Applications_, 12th USENIX Symposium on Operating Systems Design and Implementation (OSDI '16), pp. 739--753: https://www.usenix.org/conference/osdi16/technical-sessions/presentation/adya
- USENIX OSDI '16 Paper PDF: https://files.usenix.org/s3fs-public/cdn/osdi16-adya.pdf
- Google Research Publication Page: https://research.google/pubs/slicer-auto-sharding-for-datacenter-applications/
  Slicer (Adya et al., _OSDI 2016_) is Google's general-purpose auto-sharding service, handling 2--7M req/s in production across web front-ends, write-coalescing pipelines, and caches while cutting median resource usage by **63%** relative to static sharding:

3. **Hot-slice splitting & cold-slice merging**: Splits hot slices (at least 2x mean slice load while staying below 150 slices/task in aggregate) _without_ moving them immediately so finer-grained load measurements unlock better moves in the next round; merges cold slices when >50 slices/task exist, the merged load stays below mean slice load, max task load is not exceeded, and <=1% of the keyspace moves.

- Adya et al., _Slicer: Auto-Sharding for Datacenter Applications_, 12th USENIX Symposium on Operating Systems Design and Implementation (OSDI '16), pp. 739--753: https://www.usenix.org/conference/osdi16/technical-sessions/presentation/adya
