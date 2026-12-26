# Track A Supplement (A85-A87): Amazon Dynamo Sloppy Quorums, Hinted Handoff & Merkle Anti-Entropy

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems, Consensus & Fault Tolerance) -- `A85`, `A86`, `A87`
- **Created**: 2026-12-12T14:32:00Z

## 1. Scope & Motivation

Strict quorum replication (`R + W > N`) guarantees read-your-writes overlap only
when `R` and `W` operate over the exact same fixed `N` home replicas. During
network partitions or temporary node outages, strict quorums reject writes once
fewer than `W` home replicas are reachable. Amazon's Dynamo paper (DeCandia et
al., SOSP 2007) introduced a leaderless, availability-first architecture built on
consistent hashing with virtual nodes, tunable `(N, R, W)` quorums, **sloppy
quorums** with **hinted handoff**, and two-tier convergence via **read repair**
and **Merkle tree anti-entropy**.

## 2. Tunable Quorums vs. Sloppy Quorums & Hinted Handoff (`A85`)

| Mechanism                                | How It Works                                                                                                                                                                  | Trade-Off / Failure Mode                                                                                                                        |
| ---------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| **Consistent Hashing + Preference List** | Keys hash onto a ring; the first `N` distinct physical nodes clockwise form the key's preference list (skipping duplicate physical nodes from virtual nodes)                  | Uniform load distribution and bounded key movement on membership changes                                                                        |
| **Strict Quorum (`R + W > N`)**          | Coordinator requires `W` acknowledgments from the `N` home replicas on writes and `R` on reads                                                                                | Guarantees overlap between read and write sets, but sacrifices write availability during partitions                                             |
| **Sloppy Quorum**                        | If a home replica in the top `N` is unreachable, the coordinator writes to the next healthy node further down the preference list                                             | Preserves "always writable" availability, but **breaks** the strict `R + W > N` overlap guarantee during partitions (stale reads possible)      |
| **Hinted Handoff**                       | The fallback node stores the write in a separate local database with a metadata hint naming the intended home replica and periodically replays it once the home node recovers | Bridges transient outages; if the fallback node fails permanently before handoff completes, replicas diverge until background anti-entropy runs |

## 3. Divergence Handling: Vector Clocks, Read Repair & Merkle Trees (`A86`)

Because sloppy quorums allow concurrent writes on opposite sides of a partition,
Dynamo separates **causality tracking** from **replica synchronization**:

- **Vector Clocks & Sibling Reconciliation**: Each object version carries a
  `(node, counter)` vector clock. Causal descendants overwrite ancestors;
  concurrent branches are returned together as siblings for client/application
  reconciliation (or bounded last-write-wins where semantic merge is unneeded).
- **Read Repair (Foreground Convergence)**: When a coordinator collects `R`
  responses on a read and detects stale replicas, it asynchronously pushes the
  newest version(s) back to those lagging replicas. Read repair converges hot
  keys quickly but never repairs cold keys that are rarely read.
- **Merkle Tree Anti-Entropy (Background Convergence)**: Each node maintains a
  separate Merkle hash tree per virtual-node key range shared with a peer. Two
  replicas compare root hashes first; if identical, zero key data is transferred.
  If they differ, nodes traverse only differing subtrees to pinpoint mismatched
  keys in logarithmic network round-trips.

## 4. Engineering Takeaways & Operational Limits (`A87`)

- **Do Not Assume Linearizability from `R + W > N` Alone**: Under sloppy
  quorums, hinted handoff, or asynchronous read repair, `R + W > N` does not
  guarantee linearizable reads; systems requiring strict serializability or
  linearizability must use consensus (Raft/Paxos) or strict quorums without
  sloppy fallback.
- **Merkle Tree Maintenance Cost**: When nodes join or leave the ring, key
  ranges shift and affected Merkle trees must be recalculated. Dynamo's
  partitioning evolution (fixed Q equal-sized partitions decoupling partitioning
  from placement) specifically mitigates full-tree rebuild storms.
- **Hint Storage Quotas**: Bound hinted-handoff disk usage and TTLs so a long
  node outage does not fill healthy neighbor disks with unbounded hint queues.

## 5. Primary References

- DeCandia et al., "Dynamo: Amazon's Highly Available Key-value Store" (SOSP 2007):
  https://www.allthingsdistributed.com/files/amazon-dynamo-sosp2007.pdf
  | Mechanism | How It Works | Trade-Off / Failure Mode |
  | --- | --- | --- |
  | **Consistent Hashing + Preference List** | Keys hash onto a ring; the first `N` distinct physical nodes clockwise form the key's preference list (skipping duplicate physical nodes from virtual nodes) | Uniform load distribution and bounded key movement on membership changes |
  | **Strict Quorum (`R + W > N`)** | Coordinator requires `W` acknowledgments from the `N` home replicas on writes and `R` on reads | Guarantees overlap between read and write sets, but sacrifices write availability during partitions |
  | **Sloppy Quorum** | If a home replica in the top `N` is unreachable, the coordinator writes to the next healthy node further down the preference list | Preserves "always writable" availability, but **breaks** the strict `R + W > N` overlap guarantee during partitions (stale reads possible) |
  | **Hinted Handoff** | The fallback node stores the write in a separate local database with a metadata hint naming the intended home replica and periodically replays it once the home node recovers | Bridges transient outages; if the fallback node fails permanently before handoff completes, replicas diverge until background anti-entropy runs |
