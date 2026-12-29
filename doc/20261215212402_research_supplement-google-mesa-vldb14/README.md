# Google Mesa (VLDB 2014): Geo-Replicated, Near Real-Time Data Warehousing

- **Batch**: `21513-b223` (`code-producer-seat`, Track A `A295`-`A297`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: A. Gupta, F. Yang, J. Govig, A. Kirsch, K. Chan, K. Lai, S. Wu et al., _Mesa: Geo-Replicated, Near Real-Time, Scalable Data Warehousing_, PVLDB Vol. 7, No. 12, pp. 1259-1270, August 2014 (`http://www.vldb.org/pvldb/vol7/p1259-gupta.pdf`)

## 1. Design Requirements and Data Model

Mesa was built at Google to store critical advertising analytics data with simultaneous requirements for petabyte scale, near real-time batched updates (millions of row updates per second), low-latency analytical point and scan queries, and multi-datacenter geo-replication with strong consistency across replicas.

Each Mesa table is defined by a relational schema with:

- **Key space (`K`)** and **Value space (`V`)**: Every row maps a composite key to a tuple of metric values.
- **Associative aggregation function (`F`)**: Each value column declares a deterministic, associative merge function (such as `SUM`) so multiple updates to the same key can be pre-aggregated safely during ingestion, compaction, and query evaluation.
- **Multiple materialized indexes**: A single table can maintain multiple sort orders (indexes) over `K` to accelerate distinct query access patterns while sharing atomic version transitions.

## 2. Multi-Versioned Deltas and Compaction Policy

Rather than mutating files in place, Mesa represents table state as immutable, versioned **deltas** keyed by version range `[V1, V2]`:

- **Singleton deltas (`[V, V]`)**: Produced per batch update (typically every few minutes) containing newly ingested rows sorted by index key.
- **Cumulative deltas (`[V1, V2]`)**: Created asynchronously by background compaction workers merging adjacent deltas to bound read amplification.
- **Base deltas (`[0, V]`)**: Periodically rolled up from older cumulative deltas and the prior base delta to reclaim storage and keep point/range scan fan-in low.

At query time for a target snapshot version `V`, Mesa selects a minimal disjoint covering set of deltas spanning `[0, V]` and performs an on-the-fly merge-aggregation using `F`. The **delta compaction policy** governs which deltas are created and garbage-collected once no active readers reference obsolete version ranges.

## 3. Geo-Replicated Architecture and Consistency

- **Update and Metadata Plane**: A globally replicated **Committer** assigns strictly monotonic version numbers and records committed metadata in a Paxos-backed store so every datacenter observes the exact same ordered sequence of versions.
- **Decoupled Control and Data Planes**: Inside each datacenter, a **Controller** schedules background load, compaction, checksum verification, and schema-change jobs across stateless **Worker** pools, while **Query Servers** serve reads directly from immutable delta files stored on Colossus.
- **Online Schema Changes**: Because deltas are immutable and version-stamped, Mesa supports non-blocking schema evolution (adding columns or new indexes) by backfilling deltas asynchronously and atomically exposing them at a future version boundary.

## 4. Engineering Takeaways

- Modeling updates as associative deltas (`[V1, V2]`) decouples write throughput from query latency and makes multi-region replication idempotent and resumable.
- Keeping compaction policy explicit and asynchronous allows systems to trade write amplification against read fan-in without blocking ingest.
- **Primary Source**: A. Gupta, F. Yang, J. Govig, A. Kirsch, K. Chan, K. Lai, S. Wu et al., _Mesa: Geo-Replicated, Near Real-Time, Scalable Data Warehousing_, PVLDB Vol. 7, No. 12, pp. 1259-1270, August 2014 (`http://www.vldb.org/pvldb/vol7/p1259-gupta.pdf`)
