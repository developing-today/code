# Research Supplement: Abadi (2012) -- PACELC and Consistency Tradeoffs in Modern Distributed Database Systems

- **Track / Slice**: Track A (A640-A642)
- **Batch**: `21513-b482` (`code-producer-seat`)
- **Base Commit**: `716d6602fc3ade8bf8dd78af058a68f823f85df3`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Daniel J. Abadi, _Consistency Tradeoffs in Modern Distributed Database System Design: CAP is Only Part of the Story_, IEEE Computer, Vol. 45, No. 2, pp. 37-42, February 2012, DOI `10.1109/MC.2012.33` ([Semantic Scholar](https://www.semanticscholar.org/paper/Consistency-Tradeoffs-in-Modern-Distributed-System-Abadi/2dbe6e8a70c9c4340435cf09231f32fd7f49a1e1); [ODBMS](https://www.odbms.org/2012/01/consistency-tradeoffs-in-modern-distributed-database-system-design/))

## 1. Motivation and Critique of CAP-Only Framing

Abadi (2012) observes that while Eric Brewer's CAP theorem (formalized by Gilbert and Lynch in 2002) is widely cited as the primary explanation for relaxed consistency in distributed database management systems (DDBMSs), CAP alone does not account for why many modern systems sacrifice consistency even when no network partition exists.

Key arguments from the paper:

1. **Narrower practical footprint of partitions**: In day-to-day operation within well-engineered data centers, network partitions are rare compared to ordinary latency variance. A design taxonomy focused exclusively on partition behavior omits the dominant steady-state engineering tradeoff.
2. **Replication introduces a latency-vs.-consistency tradeoff without partitions**: Whenever a system replicates data for high availability or read scalability, synchronous propagation to replicas before acknowledging a write increases latency, whereas asynchronous propagation lowers latency at the cost of stale reads or divergent state.
3. **Ambiguity in informal "CA" labels**: Because partitions can always occur in asynchronous wide-area or multi-rack networks, describing a replicated system as simply "CA" obscures what happens when a partition actually strikes and how the system behaves during normal operation.

## 2. The PACELC Formulation

To unify partition behavior with steady-state replication tradeoffs, Abadi introduces **PACELC**:

> **If there is a Partition (P)**, how does the system trade off **Availability (A)** and **Consistency (C)**; **Else (E)**, when the system is running normally in the absence of partitions, how does the system trade off **Latency (L)** and **Consistency (C)**?

| Dimension | Condition               | Tradeoff Pair                            | Engineering Mechanism                                                                                             |
| --------- | ----------------------- | ---------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| **PAC**   | Network partition (`P`) | Availability (`A`) vs. Consistency (`C`) | Allow divergent writes/stale reads (`PA`) vs. reject or block operations on the minority side (`PC`).             |
| **ELC**   | Normal operation (`E`)  | Latency (`L`) vs. Consistency (`C`)      | Asynchronous replication / sloppy quorums (`EL`) vs. synchronous replication / consensus / strict quorums (`EC`). |

## 3. System Classifications Highlighted in Abadi (2012)

Abadi maps representative distributed database architectures onto the PACELC quadrants:

- **PA/EL** (e.g., **Dynamo**, **Cassandra**, **Riak**): Prioritize availability under partitions and low latency during normal operation by using asynchronous replication and tunable or eventually consistent reads/writes.
- **PC/EC** (e.g., **Bigtable**, **HBase**, **VoltDB**): Refuse to sacrifice consistency during partitions and keep replicas strongly consistent during normal operation, accepting higher coordination latency or temporary unavailability of affected partitions.
- **PA/EC** (e.g., **MongoDB** in default primary-write/local-read or configurable modes when configured for strong normal-case consistency while still allowing failover divergence under partitions): Rare in practice because systems engineered for strict steady-state consistency typically also prefer `PC` under partitions.
- **PC/EL** (e.g., **Yahoo! PNUTS**): Maintain per-record timeline consistency via a record master (`PC` behavior for master-side ordering) while serving reads from local asynchronously updated replicas to minimize read latency (`EL`).

## 4. Design Implications for Replicated Metadata and Storage Services

For distributed state, identity, or sync subsystems in `developing-today/code`:

1. **State both halves of the contract explicitly**: Specifications for replicated stores should document both partition behavior (`PA` vs. `PC`) and normal-operation write/read synchronization (`EL` vs. `EC`), rather than citing "CAP" in isolation.
2. **Separate read-path latency from write-path durability**: `PC/EL` designs demonstrate that lowering read latency via local replicas does not automatically require abandoning ordered master writes, provided callers understand staleness bounds.
3. **Measure coordination cost in steady state**: Because `E` is the common case, choosing `EC` over `EL` directly sets tail-latency budgets (round trips to quorum or consensus leaders) and should be evaluated under normal network RTT distributions as well as partition fault injection.
