# Research Supplement: Gray & Lamport (2006) -- Consensus on Transaction Commit

- **Batch / Cell**: `21513-b506` / Track A (`A673-A675`)
- **Primary Reference**: Jim Gray and Leslie Lamport, _Consensus on Transaction Commit_, ACM Transactions on Database Systems (TODS), Vol. 31, No. 1, March 2006, pp. 133--160 (`https://doi.org/10.1145/1132863.1132867`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Core Thesis: 2PC as a Special Case of Paxos Commit

Classical **Two-Phase Commit (2PC)** achieves atomic commit across `N` Resource Managers (RMs) using a single Transaction Manager (TM / coordinator), but it is **blocking**: if the coordinator fails after participants vote `Prepared`, participants must hold locks indefinitely until the coordinator recovers.

Gray and Lamport show that atomic commit is fundamentally a **consensus** problem and derive **Paxos Commit**, which tolerates up to `F` coordinator/acceptor failures without blocking by running `N` parallel instances of Paxos consensus (one per RM) over `2F + 1` acceptors. Setting `F = 0` (a single acceptor/coordinator) reduces Paxos Commit **exactly to Two-Phase Commit**.

## 2. Protocol Mechanics (Paxos Commit)

1. **Phase 1 (Prepare / Vote)**: The leader (coordinator) sends `Prepare` to all `N` RMs. Each RM durably logs its vote (`Prepared` or `Aborted`) and sends its Phase 2a/2b Paxos value (`Prepared` or `Aborted`) directly to all `2F + 1` acceptors (bypassing a separate leader hop in the failure-free case).
2. **Acceptor Quorum**: Each acceptor records the RM's vote in stable storage and forwards it to the leader (or learners). Once a majority (`F + 1`) of acceptors acknowledge `Prepared` for **every** RM `1..N`, the transaction is durably **Committed**; if any RM's Paxos instance decides `Aborted`, the transaction is **Aborted**.
3. **Leader Failure Recovery**: If the current leader fails, a new leader runs Paxos Phase 1 (`Prepare`/`Promise`) across the `2F + 1` acceptors for any undecided RM instance. For any RM whose vote has not been chosen by a majority, the new leader safely proposes `Aborted`, guaranteeing liveness without blocking as long as `F + 1` acceptors remain reachable.

## 3. Latency and Message Cost Comparison

- **2PC (`F = 0`, 1 coordinator)**:
  - Failure-free commit latency: **4 message delays** (Begin/Prepare -> Vote -> Commit -> Ack, or 2 RTTs to commit decision after prepare), **2 forced writes** per RM + **1 forced write** at the coordinator.
- **Paxos Commit (`F >= 1`, `2F + 1` acceptors)**:
  - Failure-free commit latency: **5 message delays** (only **1 extra message delay** over 2PC, because RMs send votes directly to acceptors in parallel with the leader), requiring `F + 1` acceptor forced writes in parallel rather than a single coordinator write.

## 4. Impact on Modern Distributed Databases

- Directly inspired the architecture of **Google Spanner** (2PC over Paxos-replicated participant groups and Paxos-replicated coordinator), **CockroachDB** (parallel commits + Raft-replicated transaction records), and **TiDB / FoundationDB**.
- Clarified the clean separation between **replication consensus** (keeping each shard/coordinator available despite `F` failures) and **atomic commit** (agreeing across shards whether all participants succeeded).
