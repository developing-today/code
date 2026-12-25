# Research Supplement: Davidson, Garcia-Molina, and Skeen (1985) -- Consistency in Partitioned Networks

- **Primary source**: Susan B. Davidson, Hector Garcia-Molina, and Dale Skeen, "Consistency in Partitioned Networks", _ACM Computing Surveys_, Vol. 17, No. 3, pp. 341-370, September 1985.
- **DOI**: `https://doi.org/10.1145/5505.5508`
- **Track / Batch**: Track A (`A682-A684`) / `21513-b513`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Fundamental Impossibility Framed Before CAP

Fifteen years before Brewer's CAP conjecture (2000) and Gilbert & Lynch's formal proof (2002), Davidson, Garcia-Molina, and Skeen (1985) surveyed replicated database behavior under network partitions and stated the core tradeoff cleanly: **no partitioned-network strategy can simultaneously guarantee full availability for updates in every partition and strict global serializability (one-copy consistency) without risking conflicting executions**.

## 2. Two-Axis Taxonomy of Partition Strategies

The paper classifies all partition-handling strategies along two orthogonal axes:

1. **Pessimistic vs. Optimistic**:
   - **Pessimistic strategies** prevent inconsistencies from ever occurring by restricting operations during a partition (for example, allowing updates only in a single distinguished partition containing a primary copy or a majority quorum). Reconciliation on merge is trivial (catch-up log replay), at the cost of blocking writes in minority partitions.
   - **Optimistic strategies** allow transactions to execute freely in _all_ partitions to maximize availability, then detect and resolve conflicts when partitions reconnect (via transaction rollbacks, compensating transactions, or semantic merging).
2. **Syntactic vs. Semantic**:
   - **Syntactic strategies** treat transactions as opaque read/write sets (`R(x)`, `W(x)`) and enforce serializability without domain knowledge (e.g., primary-site locking, Gifford weighted voting, Davidson's optimistic precedence-graph cycle detection).
   - **Semantic strategies** exploit application-level properties (commutativity of increments/decrements, escrow/quota splitting, idempotent set unions, compensating actions) to permit safe concurrent updates across partitions that would look conflicting syntactically.

## 3. Representative Mechanisms Analyzed

- **Pessimistic syntactic**: Primary-copy replication, majority/weighted quorum voting (Thomas 1979, Gifford 1979), dynamic voting / missing-writes protocols.
- **Optimistic syntactic (Davidson's Precedence Graph)**: Each partition logs local read/write sets; on reconnection, a merged precedence graph combines intra-partition order with inter-partition read-before-write edges. Cycles indicate non-serializable conflicts, resolved by backing out a minimum-cost feedback vertex set of transactions.
- **Optimistic semantic**: Log-transformation and merge procedures (precursor to CRDTs and operational transformation) plus compensating transactions when external side effects cannot be rolled back.

## 4. Enduring Design Relevance

- **Direct bridge to modern distributed systems**: Pessimistic syntactic maps to Raft/Paxos/Spanner; optimistic semantic maps to CRDTs, Dynamo-style vector-clock reconciliation, and offline-first sync engines.
- **Explicit reconciliation cost**: Optimistic strategies defer coordination cost from _partition time_ to _merge time_; if conflict rates are high or rollbacks trigger cascading aborts, optimistic availability collapses into unacceptable reconciliation overhead.
