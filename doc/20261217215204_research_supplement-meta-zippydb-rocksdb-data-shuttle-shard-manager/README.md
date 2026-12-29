# Meta ZippyDB: RocksDB, Data Shuttle Multi-Paxos, Shard Manager, and mu-Shards

- **Track / Cells**: Track A (`A421`-`A423`)
- **Batch**: `21513-b317` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://engineering.fb.com/2021/08/06/core-infra/zippydb/>
- **Companion Summary**: <https://codito.in/zippydb-at-fb/>

## 1. Architecture and Core Building Blocks

ZippyDB is Meta's (Facebook's) largest general-purpose distributed key-value store, built by composing modular infrastructure components rather than a monolithic storage stack:

- **Storage engine**: Uses **RocksDB** locally on each shard replica, exposing get, put, delete, batch writes, prefix iteration, range deletes, and per-object TTL cleanup piggybacked on RocksDB compaction.
- **Replication (`Data Shuttle`)**: A reusable consensus and replication library layered over RocksDB. Each shard is replicated across geographically distributed regions within a multi-tenant **Tier**. Global-scope replicas participate in **Multi-Paxos** synchronous replication for durability and availability, while additional follower replicas tail the replicated log asynchronously to serve low-latency regional reads.
- **Shard management (`Shard Manager`)**: An external control plane (backed by ZooKeeper-based distributed configuration) that owns shard placement, load balancing, failure-domain constraints, membership, and epoch-based leader election.

## 2. Two-Level Sharding: `p-shards` and `mu-shards`

To decouple application data locality from physical storage balancing, ZippyDB separates logical and physical sharding:

- **`mu-shards` (micro-shards)**: Application-visible logical locality units that group related keys together.
- **`p-shards` (physical shards)**: Internal 50-100 GB storage units, each hosting roughly 10,000 `mu-shards`.
- **Transparent resharding and placement**: Because applications target `mu-shards`, ZippyDB can split or migrate `p-shards` without application changes. Mapping `mu-shards` to `p-shards` supports both static **compact mapping** (changing only on shard splits) and dynamic **Akkio** placement (relocating hot `mu-shards` toward the regions accessing them most frequently).

## 3. Consistency, Leases, and Conditional Writes

1. **Epoch leases for strong reads**: Each replication epoch has a single leader holding a heartbeat-renewed lease. The primary serves strong reads locally while its lease is valid; if lease renewal is delayed or uncertain, strong reads fall back to a Paxos **quorum check and read** to preserve linearizability.
2. **Configurable read trade-offs**: Applications can select strong reads, bounded-staleness reads, or eventual local reads from asynchronous followers, plus opt-in caching and pub-sub mutation streams per shard.
3. **Conditional writes vs. transactions**: ZippyDB supports both transactions and single-round-trip **conditional writes** (precondition checked on the server), avoiding a separate client read when preconditions can be computed up front.

## 4. Relevance to Spec-Gen and Distributed KV Verification

ZippyDB's modular separation defines clear verification boundaries for distributed KV specifications:

- Lease-expiry fallback: strong reads MUST escalate to quorum verification whenever primary lease validity cannot be proven locally.
- Epoch fencing: Shard Manager leader handoffs must prevent stale-epoch primaries from committing writes or serving linearizable reads.
- `mu-shard` to `p-shard` migration invariants: prefix scans and range deletes scoped to a `mu-shard` must remain atomic across physical splits and Akkio relocations.
