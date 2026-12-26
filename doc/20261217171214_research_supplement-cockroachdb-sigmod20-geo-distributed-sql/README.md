# CockroachDB (SIGMOD '20): The Resilient Geo-Distributed SQL Database

- **Track / Cells**: Track A (`A409`, `A410`, `A411`)
- **Batch**: `21513-b308`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Paper**: Rebecca Taft et al. (Cockroach Labs), _CockroachDB: The Resilient Geo-Distributed SQL Database_, ACM SIGMOD 2020 (pp. 1493-1509)
- **Reference Sources**:
  - https://www.researchgate.net/publication/341744190_CockroachDB_The_Resilient_Geo-Distributed_SQL_Database
  - http://muratbuffalo.blogspot.com/2022/03/cockroachdb-resilient-geo-distributed.html

## Layered Architecture: Ordered KV Store + Multi-Raft Ranges

CockroachDB implements a PostgreSQL-compatible distributed SQL layer on top of a single monolithic, sorted, multi-version key-value store (backed by RocksDB, later Pebble):

- **Ranges**: The global ordered keyspace is dynamically partitioned into contiguous chunks called **Ranges** (historically ~64 MiB default; ranges split as they grow and merge when small). Range addressing is maintained in a two-level system meta index cached aggressively across nodes.
- **Multi-Raft replication**: Each Range is an independent **Raft consensus group** (typically 3 or 5 replicas spread across failure domains such as racks, availability zones, or geographic regions). Replication and failover operate per Range rather than per monolithic database primary.
- **Range Leaseholders**: Within each Range's Raft group, one replica (normally co-located with the Raft leader) holds a time-bounded **lease**. The leaseholder serves authoritative linearizable reads without a Raft quorum round trip and coordinates writes for that Range. Pinning table or duplicate-index leaseholders to specific regions supports fast local reads and data-domiciling compliance.

## Concurrency Control Without Specialized Clock Hardware

Unlike Spanner's TrueTime hardware (GPS + atomic clocks), CockroachDB runs on commodity servers using **Hybrid Logical Clocks (HLC)**:

- **HLC timestamps**: Combine physical wall-clock time (synchronized via NTP/chrony) with a logical counter, enforcing a configurable maximum clock offset bound (default `500 ms`). Nodes exceeding the offset bound self-terminate to preserve consistency guarantees.
- **MVCC storage**: Values are never overwritten in place; updates append new timestamped versions and deletes write tombstones, enabling non-blocking snapshot reads and serializable isolation across arbitrary Ranges.

## Distributed Transactions: Write Intents and Parallel Commits

Any SQL node receiving a client request acts as the **transaction coordinator**:

1. **Transaction Record**: Each distributed transaction has a canonical Transaction Record tracking its atomic state (`PENDING`, `STAGING`, `COMMITTED`, or `ABORTED`).
2. **Write Intents**: Provisional MVCC writes pointing back to the Transaction Record. Readers encountering an uncommitted intent consult the Transaction Record (or wait/push timestamps) to preserve serializability.
3. **Parallel Commits (SIGMOD '20 Section 4.2)**: Rather than paying two sequential wide-area Raft round trips (write all intents, then commit the transaction record), the coordinator pipelines the final batch of Write Intents concurrently with transitioning the Transaction Record to `STAGING` (listing all in-flight intent keys). Once all intent writes and the `STAGING` record replicate to quorum, the transaction is durably committed in **a single Multi-Raft consensus round trip**, and the coordinator acknowledges the client while asynchronously resolving intents and marking the record `COMMITTED`.

- **Paper**: Rebecca Taft et al. (Cockroach Labs), _CockroachDB: The Resilient Geo-Distributed SQL Database_, ACM SIGMOD 2020 (pp. 1493-1509)
