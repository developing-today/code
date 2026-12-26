# Google F1 (VLDB 2013): Hierarchical Clustering on Spanner, Optimistic Lock-Column Transactions, and Non-Blocking Schema Changes

- **Batch**: `21513-b209` (Track A, items `A277`-`A279`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**: [Shute et al., _F1: A Distributed SQL Database That Scales_, Proc. VLDB Endowment Vol. 6 No. 11 (2013), pp. 1068-1079](http://www.vldb.org/pvldb/vol6/p1068-shute.pdf)

## 1. Hybrid SQL Layer Atop Spanner and Hierarchical Schemas (`A277`)

F1 is Google's distributed relational database built on top of Spanner to combine relational SQL semantics, ACID transactions, and secondary indexes with NoSQL-grade horizontal scalability and high availability across geographically distributed datacenters.

- **Separation of concerns**: Spanner handles lower-level persistence, caching, synchronous replication, sharding, location lookups, and distributed transactions; F1 provides stateless SQL query processing, schema management, and client-facing ORM/transaction primitives.
- **Hierarchical table clustering**: F1 schemas make physical locality explicit by interleaving child table rows under ancestor rows inside Spanner directories (each directory holds one or more fragments replicated in Spanner groups). Co-locating parent and child records cuts cross-datacenter RPC counts during joins and transactional reads, complemented by structured protocol-buffer columns and explicit client batching/asynchronous reads.

## 2. Three Transaction Modes and Hidden Lock Columns (`A278`)

Every F1 transaction consists of multiple reads optionally followed by a single atomic write commit, exposed in three interoperable modes:

| Transaction Mode         | Concurrency Mechanism                                                                                                                                    | Operational Role                                                                                             |
| ------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| **Snapshot**             | Read-only repeatable reads at a fixed Spanner snapshot timestamp.                                                                                        | Lock-free consistent reads independent of concurrent writers.                                                |
| **Pessimistic**          | Maps directly onto Spanner's underlying locking transactions.                                                                                            | High-contention updates where upfront locks reduce abort retries.                                            |
| **Optimistic (default)** | Lock-free read phase of arbitrary duration + short commit-time validation against a hidden per-row **lock column** storing last-modification timestamps. | Default client mode; supports long-lived interactive or debugged transactions without holding Spanner locks. |

- **Mixed-mode ACID safety**: F1 allows clients to mix optimistic and pessimistic transactions arbitrarily while preserving ACID guarantees because **all** F1 writes update the last-modification timestamp in every relevant lock column; if any re-read lock-column timestamp differs at commit time, F1 aborts the optimistic transaction cleanly.
- **Flexible locking granularity**: Schemas can define multiple lock columns per row to increase concurrency across disjoint column subsets.

## 3. Asynchronous Non-Blocking Schema Evolution (`A279`)

Because F1 runs across many stateless servers in multiple datacenters with in-memory schema caches, atomic stop-the-world schema updates and table locking are unacceptable for mission-critical workloads (where schema changes are queued and applied daily).

- F1 executes all schema changes (including adding columns and secondary indexes) asynchronously and non-blockingly so queries and transactions continue uninterrupted on tables undergoing evolution.
- Coordination relies on bounded schema-version lease windows and multi-stage state transitions so no two active F1 servers ever diverge by more than one schema version, preventing corrupt index writes or inconsistent reads during rollout.

## 4. Systems Design Takeaways

- Explicit parent-child table interleaving turns expensive distributed joins into single-directory local reads.
- Hidden last-modification lock columns allow optimistic and pessimistic transactions to coexist safely without holding long-lived distributed locks during client think time.
- **Primary Source**: [Shute et al., _F1: A Distributed SQL Database That Scales_, Proc. VLDB Endowment Vol. 6 No. 11 (2013), pp. 1068-1079](http://www.vldb.org/pvldb/vol6/p1068-shute.pdf)
  | Transaction Mode | Concurrency Mechanism | Operational Role |
  | --- | --- | --- |
  | **Snapshot** | Read-only repeatable reads at a fixed Spanner snapshot timestamp. | Lock-free consistent reads independent of concurrent writers. |
  | **Pessimistic** | Maps directly onto Spanner's underlying locking transactions. | High-contention updates where upfront locks reduce abort retries. |
