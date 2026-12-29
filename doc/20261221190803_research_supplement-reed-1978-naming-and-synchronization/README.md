# Research Supplement: Reed (1978) -- Naming and Synchronization in a Decentralized Computer System

- **Batch / Cell**: `21513-b504` / Track A (`A670-A672`)
- **Primary Reference**: David P. Reed, _Naming and Synchronization in a Decentralized Computer System_, MIT Laboratory for Computer Science Technical Report MIT/LCS/TR-205, September 1978 (`https://dspace.mit.edu/handle/1721.1/16279`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Historical Significance

David Reed's 1978 MIT PhD dissertation is the foundational work that introduced **Multi-Version Concurrency Control (MVCC)** and **Multi-Version Timestamp Ordering (MVTO)**. Rather than serializing concurrent readers and writers via mutual-exclusion locks over a single mutable state (as in two-phase locking), Reed modeled every mutable object as an append-only history of immutable **versions** indexed by **pseudo-time**.

## 2. Pseudo-Time and Immutable Object Versions

- **Pseudo-time (`T`)**: Every transaction (called a _pseudo-temporal environment_ or action) is assigned a unique, totally ordered timestamp `T` before it executes. Pseudo-time does not require synchronized physical wall clocks; it only requires causal consistency and uniqueness across decentralized nodes.
- **Versions (Tokens)**: Each version `V` of an object stores:
  - Its creation timestamp `W(V)` (the timestamp of the writing transaction).
  - Its maximum read timestamp `R(V)` (the largest timestamp of any transaction that has read `V`), forming a validity interval `[W(V), R(V)]`.

## 3. Multi-Version Timestamp Ordering (MVTO) Rules

When transaction `T` accesses an object:

1. **Read(`T`)**: Locate the version `V` with the largest creation timestamp `W(V) <= T`. Return `V`'s value and update `R(V) = max(R(V), T)`. Because older versions are retained, read-only transactions never block writers and never abort due to later writes.
2. **Write(`T`, val)**: Locate the version `V` with the largest `W(V) <= T`.
   - If `R(V) > T`, a transaction with a later timestamp has already read `V` (expecting no intervening write at `T`), so `T` MUST **abort** and retry with a newer timestamp.
   - Otherwise (`R(V) <= T`), create a new version `V_new` with `W(V_new) = T` and `R(V_new) = T`.

## 4. Atomic Multi-Object Commits (Possibilities and Commit Records)

To make multi-object updates atomic in a decentralized system without holding long-lived locks:

- Tentative writes create **tokens (possibilities)** linked to a single shared **commit record** (initially in state `UNKNOWN`).
- Readers encountering a tentative token created by `W(V) <= T` wait for (or help resolve) the commit record to transition to `COMMITTED` or `ABORTED`.
- Atomicity is achieved by a single atomic state transition on the commit record from `UNKNOWN` to `COMMITTED` (or `ABORTED` on timeout/failure), foreshadowing modern distributed MVCC designs such as Percolator, Spanner, CockroachDB, and TiKV.

## 5. Practical Relevance to Modern Systems

- Reed's core insight -- separating logical snapshot visibility (immutable versions) from physical mutation -- underpins PostgreSQL MVCC, MySQL InnoDB, SQLite WAL, and distributed transactional KV stores.
- Trade-offs identified in the thesis remain central today: garbage collection of obsolete versions, timestamp skew under decentralized clocks, and read-timestamp bookkeeping overhead.
