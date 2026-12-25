# Research Supplement: Distributed Consensus (Raft) vs. Coordination-Free State (CALM Theorem) (Track H: H31-H33)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track H (H31 Raft replicated log consensus and linearizable state machines, H32 the CALM theorem distinguishing monotonic coordination-free programs from non-monotonic coordination points, H33 OpenRaft in Rust and hybrid local-first plus consensus boundaries)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID combines offline-first collaborative editing with operations that genuinely require global uniqueness or strict ordering (such as MLS epoch commits, handle registration, or quota enforcement):

1. What guarantees and failure modes define Raft leader-based consensus, and what latency/availability cost does it impose?
2. How does the CALM (Consistency As Logical Monotonicity) theorem formally classify which application operations can run without coordination versus which require consensus?
3. How can ID draw a clean architectural boundary between coordination-free local-first state and small, isolated consensus domains (such as `openraft`)?

## 2. Primary Source Findings

### 2.1 Raft Replicated State Machines (H31)

Raft decomposes consensus into leader election, log replication, and safety: a cluster of `2f + 1` nodes tolerates `f` crash failures and commits each log entry only after a quorum acknowledges it (see [Ongaro & Ousterhout, In Search of an Understandable Consensus Algorithm](https://raft.github.io/raft.pdf)).

- **Availability and latency trade-off**: Because every write requires at least one leader-to-quorum round trip, Raft cannot accept writes during a minority partition (CP under CAP) and is unsuited for disconnected offline-first clients.
- **Rust production embedding**: `openraft` provides an async-Rust Raft implementation with pluggable storage/network traits, joint-consensus membership changes, and linearizable read leases (see [databendlabs/openraft Repository](https://github.com/databendlabs/openraft) and [openraft Crate Documentation](https://docs.rs/openraft/latest/openraft/)).

### 2.2 The CALM Theorem (H32)

The CALM theorem proves that a distributed program has a consistent, coordination-free implementation if and only if it is **logically monotonic** - meaning adding more input facts never retracts a previously derived output (see [Keeping CALM: When Distributed Consistency is Easy (CACM)](https://cacm.acm.org/research/keeping-calm/) and [CALM arXiv Paper 1901.01930](https://arxiv.org/abs/1901.01930)).

- **Monotonic (coordination-free)**: Appending signed journal entries, CRDT set/counter merges, content-addressed blob replication, and immutable snapshot caching require zero global locks and remain available offline.
- **Non-monotonic (requires coordination)**: Unique name registration ("claim handle X only if no one else already claimed X"), non-negative balance/quota enforcement, and total ordering of group membership epochs (such as MLS Commits) contain negation or global thresholds and therefore require consensus or a designated serializer.

### 2.3 Hybrid Local-First + Consensus Architecture (H33)

Trying to force all user data through Raft destroys offline UX; conversely, trying to fake uniqueness or epoch ordering without coordination produces silent forks or double-spends.

- **Isolate non-monotonic cores**: Keep the consensus state machine tiny and deterministic (only membership epochs, handle claims, or lease grants), while storing bulk documents, rich edits, and media in monotonic, coordination-free CRDT/CAS structures outside the consensus log.

## 3. Comparative Summary

| Operation Class                     | Logical Property      | Offline Capable              | Mechanism                                | Examples in ID                             |
| ----------------------------------- | --------------------- | ---------------------------- | ---------------------------------------- | ------------------------------------------ |
| Append-only journals & CRDTs        | Monotonic             | Yes                          | Local write + async merge                | Notes, canvas edits, chat payloads, blobs  |
| MLS Commit ordering / handle claims | Non-monotonic         | No (needs serializer/quorum) | Raft (`openraft`) or single-leader relay | Group epoch advances, global names, leases |
| Read-only historical snapshots      | Immutable / monotonic | Yes                          | CAS digest verification                  | Past versions, published bundles           |

## 4. Design Takeaways for ID

1. **Apply the CALM test during every protocol design**: Before introducing a lock, leader, or Raft group, check whether the operation can be reframed monotonically (for example, append-only signed events or CRDT state) to preserve offline availability.
2. **Keep consensus groups small and metadata-only**: Where strict linearization is unavoidable (relay cluster metadata, MLS Commit sequencing, unique registries), isolate it in a compact `openraft` state machine rather than replicating bulk application payloads through Raft.
3. **Make coordination boundaries explicit in the UI**: Clearly distinguish immediately saved local monotonic edits from pending coordinated actions (like claiming a global handle or rotating a group epoch) so users understand offline vs. synced state.

## 5. References

1. [In Search of an Understandable Consensus Algorithm (Raft Paper)](https://raft.github.io/raft.pdf)
2. [Keeping CALM: When Distributed Consistency is Easy (CACM)](https://cacm.acm.org/research/keeping-calm/)
3. [Keeping CALM: When Distributed Consistency is Easy (arXiv:1901.01930)](https://arxiv.org/abs/1901.01930)
4. [databendlabs/openraft Repository](https://github.com/databendlabs/openraft)
5. [openraft Crate Documentation](https://docs.rs/openraft/latest/openraft/)
   | Operation Class | Logical Property | Offline Capable | Mechanism | Examples in ID |
   | --- | --- | --- | --- | --- |
   | Append-only journals & CRDTs | Monotonic | Yes | Local write + async merge | Notes, canvas edits, chat payloads, blobs |
   | MLS Commit ordering / handle claims | Non-monotonic | No (needs serializer/quorum) | Raft (`openraft`) or single-leader relay | Group epoch advances, global names, leases |
   | Read-only historical snapshots | Immutable / monotonic | Yes | CAS digest verification | Past versions, published bundles |
