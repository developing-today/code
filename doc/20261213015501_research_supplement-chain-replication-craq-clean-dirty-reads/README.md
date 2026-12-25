# Research Supplement: Chain Replication & CRAQ (Clean/Dirty Versioned Reads)

- **Batch**: `21513-b88` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A115`-`A117`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes classical **Chain Replication** (van Renesse & Schneider, OSDI 2004) and **CRAQ -- Chain Replication with Apportioned Queries** (Terrace & Freedman, USENIX ATC 2009). It explains how linear chains achieve strong consistency (linearizability) with minimal coordinator fan-out, how CRAQ eliminates the tail read bottleneck via clean/dirty object versions, and how chain reconfiguration handles head, tail, and intermediate node failures.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Classical Chain Replication (van Renesse & Schneider, 2004)

Per [Chain Replication for Supporting High Throughput and Availability](https://www.usenix.org/legacy/event/osdi04/tech/full_papers/renesse/renesse.pdf), replicas of an object are organized into a linear chain `H -> H+1 -> ... -> T` connected by reliable FIFO links:

- **Update Processing (Head-to-Tail)**: Clients send all updates to the **head** (`H`). Each replica applies the update locally and forwards it sequentially to its successor. When the update reaches the **tail** (`T`), it is committed, and `T` sends the reply directly to the client while propagating `ack(r)` backwards up the chain so predecessors can trim their `Sent_i` buffers.
- **Query Processing (Tail Only)**: Clients direct all queries to the **tail** (`T`), which processes them atomically against its local state.
- **Update Propagation Invariant**: Because links are reliable FIFO, for any two servers `i <= j` in the chain, the sequence of updates processed by `j` is a prefix of the sequence processed by `i` (`Hist_j <= Hist_i`). Therefore, every update observed at `T` is guaranteed to exist on all `C` replicas before `T` commits it.
- **Failure Handling (via Paxos-Replicated Master)**:
  - _Head failure_: Master removes `H` and promotes `H+1` as new head; updates not yet forwarded from `H` are cleanly dropped (never committed at `T`), while queries at `T` continue uninterrupted.
  - _Tail failure_: Master removes `T` and promotes `T-1` as new tail; all committed updates are already at `T-1` by the prefix invariant.
  - _Internal node `S` failure_: Master links `S-1` directly to `S+1`; `S-1` resends its `Sent_{S-1}` unacknowledged updates to `S+1` to preserve the prefix invariant.
  - _Fault tolerance_: A chain of length `C` tolerates up to `C - 1` fail-stop server crashes.

### 2.2 CRAQ: Chain Replication with Apportioned Queries (Terrace & Freedman, 2009)

Per [Object Storage on CRAQ](https://www.usenix.org/legacy/event/usenix09/tech/full_papers/terrace/terrace.pdf), classical Chain Replication bottlenecks read-mostly workloads on the single tail node `T`. CRAQ scales strongly consistent reads across all `C` replicas:

- **Multi-Version Clean/Dirty State**: Every node stores a list of monotonically versioned entries per object, each tagged `clean` or `dirty`.
- **Write Propagation**: When a non-tail node receives a write from its predecessor, it appends the new version marked **dirty** and forwards it downstream. When the **tail** receives the write, it marks the version **clean** (committed) and sends an acknowledgement back up the chain. Upon receiving the ack, each predecessor promotes that version to **clean** and garbage-collects all older versions.
- **Strong Read Protocol (Any Replica)**:
  - If the latest known version of the object on the queried replica is **clean** (equivalently, the node holds a single version), the replica returns it locally with zero cross-node RPCs.
  - If the latest known version is **dirty** (a write is currently in flight), the replica issues a lightweight **version query** to the tail `T` asking for the tail's last committed version number, and returns the matching locally stored version.
- **Linearizability Guarantee**: A non-tail node never returns a dirty version without tail confirmation, nor does it return a stale clean version while a newer write has already been exposed by the tail.

## 3. Architectural Trade-Offs & Failure Modes

| Dimension             | Classical Chain Replication                              | CRAQ                                                         | Raft / Multi-Paxos Quorum                                |
| --------------------- | -------------------------------------------------------- | ------------------------------------------------------------ | -------------------------------------------------------- |
| Read throughput       | Bounded by single tail `T`                               | Scales linearly with chain size `C` on read-mostly workloads | Bounded by leader (unless ReadIndex/follower reads used) |
| Write latency         | `C - 1` serial hops (higher tail latency)                | `C - 1` serial hops                                          | 1 RTT to majority quorum                                 |
| Straggler sensitivity | High: any single slow replica stalls all writes          | High: any slow replica stalls commits and keeps keys dirty   | Low: tolerates `f` slow replicas out of `2f + 1`         |
| Failure model         | Fail-stop + external replicated master (Paxos/ZooKeeper) | Fail-stop + external replicated master                       | Self-contained crash-fault consensus                     |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Chain Replication for Supporting High Throughput and Availability (OSDI 2004)](https://www.usenix.org/legacy/event/osdi04/tech/full_papers/renesse/renesse.pdf)
- [Object Storage on CRAQ: High-Throughput Chain Replication for Read-Mostly Workloads (USENIX ATC 2009)](https://www.usenix.org/legacy/event/usenix09/tech/full_papers/terrace/terrace.pdf)
  - _Head failure_: Master removes `H` and promotes `H+1` as new head; updates not yet forwarded from `H` are cleanly dropped (never committed at `T`), while queries at `T` continue uninterrupted.
  - _Tail failure_: Master removes `T` and promotes `T-1` as new tail; all committed updates are already at `T-1` by the prefix invariant.
  - _Internal node `S` failure_: Master links `S-1` directly to `S+1`; `S-1` resends its `Sent_{S-1}` unacknowledged updates to `S+1` to preserve the prefix invariant.
  - _Fault tolerance_: A chain of length `C` tolerates up to `C - 1` fail-stop server crashes.
    | Dimension | Classical Chain Replication | CRAQ | Raft / Multi-Paxos Quorum |
    | --- | --- | --- | --- |
    | Read throughput | Bounded by single tail `T` | Scales linearly with chain size `C` on read-mostly workloads | Bounded by leader (unless ReadIndex/follower reads used) |
    | Write latency | `C - 1` serial hops (higher tail latency) | `C - 1` serial hops | 1 RTT to majority quorum |
    | Straggler sensitivity | High: any single slow replica stalls all writes | High: any slow replica stalls commits and keeps keys dirty | Low: tolerates `f` slow replicas out of `2f + 1` |
    | Failure model | Fail-stop + external replicated master (Paxos/ZooKeeper) | Fail-stop + external replicated master | Self-contained crash-fault consensus |
