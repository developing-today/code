# Research Supplement: CockroachDB (SIGMOD 2020) -- Geo-Distributed Multi-Raft SQL Architecture

- **Batch**: `21513-b151` (`code-producer-seat`)
- **Track / Cells**: Track A (`A199`-`A201`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Taft et al., [CockroachDB: The Resilient Geo-Distributed SQL Database (ACM SIGMOD 2020)](https://www.researchgate.net/publication/341744190_CockroachDB_The_Resilient_Geo-Distributed_SQL_Database) ([Cockroach Labs Paper Overview](https://www.cockroachlabs.com/guides/cockroachdb-the-resilient-geo-distributed-sql-database-sigmod-2020/), [Blog Announcement](https://www.cockroachlabs.com/blog/cockroachdb-sigmod-2020/)), focusing on its shared-nothing Multi-Raft Range storage layer, leaseholder/replica placement, and MVCC serializable transaction model on commodity hardware.

## 2. Monolithic Key Space and Multi-Raft Ranges (`A199`)

CockroachDB maps both SQL user tables/indexes and internal system metadata onto a single lexicographically ordered key-value space:

- **~64 MiB contiguous Ranges**: The key space is dynamically split and merged into contiguous ordered chunks (~64 MiB each) called **Ranges**.
- **Two-level Range index**: Range-to-node routing metadata is stored in a two-level index inside special system Ranges that are aggressively cached on gateway nodes for fast key lookups.
- **Per-Range Raft consensus**: Each Range forms an independent Raft consensus group replicated across nodes (typically 3 or 5 replicas), enabling horizontal scaling of both storage and write throughput without a single global consensus bottleneck.
- **Leaseholders**: One replica per Range holds a time-bounded **lease** (typically colocated with the Raft leader) and serves authoritative linearizable reads locally without a full Raft round-trip, while coordinating writes through Raft.

## 3. Failure-Domain Placement and Geo-Distribution (`A200`)

- **Automatic rebalancing & recovery**: When nodes join, leave, or fail, CockroachDB automatically splits hot/large Ranges, migrates replicas, and up-replicates under-replicated Ranges to restore fault tolerance.
- **Zone constraints & data domiciling**: Operators tag nodes with locality attributes (region, datacenter, rack, disk) and attach placement constraints/preferences so replicas spread across distinct failure domains while honoring data-domiciling rules and trading off cross-region latency against survivability.

## 4. MVCC Serializable Distributed Transactions (`A201`)

CockroachDB implements distributed ACID transactions at **SERIALIZABLE** isolation (its default and strongest isolation level) across arbitrary Ranges using Multi-Version Concurrency Control (MVCC), write intents, and hybrid logical clocks (HLC) on commodity hardware without requiring specialized atomic-clock hardware:

- **Write intents & atomic commit record**: Writes lay down provisional MVCC values (write intents) pointing to a single transaction record; flipping that record to `COMMITTED` atomically makes all distributed intents visible.
- **Read/write timestamp uncertainty**: Because commodity clocks have bounded skew (unlike TrueTime's tighter hardware bounds), transactions encountering values within the clock-uncertainty window perform read refreshes or transaction restarts to preserve serializability.

## 5. Actionable Engineering & Lint Takeaways

1. **Avoid monotonically increasing primary keys (e.g., `SERIAL` / sequential integers) in range-partitioned SQL**: Sequential inserts concentrate writes onto the last Range's single leaseholder; prefer UUIDs or hash-sharded indexes for high-throughput multi-region writes.
2. **Design client retry loops for `40001` (`serialization_failure`)**: Under optimistic MVCC serializability with HLC clock skew, application transaction wrappers must handle retryable `SQLSTATE 40001` errors cleanly.
3. **Verify locality tags across failure domains**: Ensure cluster topology enforces at least 3 distinct failure domains (AZs/regions) before relying on automatic Raft quorum survivability.

## 6. References

- [ACM SIGMOD 2020 Paper: CockroachDB: The Resilient Geo-Distributed SQL Database](https://www.researchgate.net/publication/341744190_CockroachDB_The_Resilient_Geo-Distributed_SQL_Database)
- [Cockroach Labs Guide: SIGMOD 2020 White Paper](https://www.cockroachlabs.com/guides/cockroachdb-the-resilient-geo-distributed-sql-database-sigmod-2020/)
- [Cockroach Labs Blog: SIGMOD 2020 Research Paper](https://www.cockroachlabs.com/blog/cockroachdb-sigmod-2020/)
