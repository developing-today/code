# Track A Supplement (A100-A102): Calvin Deterministic Distributed Transactions & Sequencer-Ordered Locking

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems & Consensus) -- `A100`, `A101`, `A102`
- **Created**: 2026-12-12T20:19:00Z

## 1. Scope & Motivation

Traditional distributed ACID databases (such as Spanner) execute cross-shard
transactions under two-phase locking (2PL) and finalize them with two-phase
commit (2PC), holding locks across WAN coordinator round trips and inflating
contention footprints. Calvin (Thomson et al., SIGMOD 2012) eliminates 2PC
altogether by agreeing on a global transaction input order _before_ execution
and running a deterministic lock manager across replicas.

## 2. Three-Layer Architecture & Deterministic Locking (`A100`)

| Layer                | Responsibility                                      | Key Mechanism                                                                                                                                                                  |
| -------------------- | --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Sequencing Layer** | Globally orders transaction inputs before execution | Collects requests into short epochs (e.g., 10 ms), replicates transaction _inputs_ (asynchronously or via Paxos) rather than physical write effects                            |
| **Scheduling Layer** | Executes ordered transactions deterministically     | Strict 2PL with one ordering invariant: if `T_A` precedes `T_B` in the global sequence and both access record `R`, `T_A` MUST request and acquire its lock on `R` before `T_B` |
| **Storage Layer**    | Pluggable CRUD key-value/record store               | Replicas apply identical deterministic execution plans, reaching identical states without distributed commit coordination                                                      |

- **No Distributed Commit Protocol**: Because non-deterministic aborts (such as
  node crashes) are masked by active replication and deterministic logic runs
  identically everywhere, partitions never hold locks waiting for a 2PC
  coordinator decision.

## 3. Dependent Transactions, Disk I/O & Checkpointing (`A101`)

- **Optimistic Lock Location Prediction (OLLP)**: Deterministic locking
  requires knowing a transaction's full read/write set up front. For dependent
  transactions whose keys depend on an initial lookup (e.g., secondary index
  reads), Calvin runs an unreplicated _reconnaissance query_ first to discover
  keys, submits the transaction with those keys, and validates after lock
  acquisition that the read set did not change (retrying if stale).
- **Disk Prefetching**: To avoid stalling lock holders on cold disk reads,
  sequencers can trigger storage prefetch warmup requests and delay scheduling
  by estimated I/O latency.
- **Checkpointing (Zig-Zag Variant)**: Because only transaction inputs are
  logged, recovery combines periodic consistent checkpoints (freezing one
  replica or using a two-version Zig-Zag virtual consistency point) with
  deterministic log replay.

## 4. Operational Trade-Offs vs Spanner/2PC (`A102`)

- **High Throughput Under Contention, No Interactive SQL**: Calvin excels at
  stored-procedure / single-shot transactions across partitions (sustaining
  hundreds of thousands of TPC-C TPS in the SIGMOD 2012 evaluation), but cannot
  directly execute multi-round conversational interactive transactions
  (`BEGIN ... client logic ... COMMIT`) without client-side batching or
  reconnaissance rewrites.
- **Epoch Batching Latency**: Adding a sequencing epoch introduces a small
  baseline latency floor in exchange for drastically higher cross-partition
  throughput under contention.

## 5. Primary References

- Thomson, A., Diamond, T., Weng, S.-C., Ren, K., Shao, P., & Abadi, D. J. -- Calvin: Fast Distributed Transactions for Partitioned Database Systems (ACM SIGMOD 2012):
  https://cs.yale.edu/homes/thomson/publications/calvin-sigmod12.pdf
- Adrian Colyer (the morning paper) -- Calvin: Fast Distributed Transactions for Partitioned Database Systems (March 2019):
  https://blog.acolyer.org/2019/03/29/calvin-fast-distributed-transactions-for-partitioned-database-systems/
  altogether by agreeing on a global transaction input order _before_ execution
  | Layer | Responsibility | Key Mechanism |
  | --- | --- | --- |
  | **Sequencing Layer** | Globally orders transaction inputs before execution | Collects requests into short epochs (e.g., 10 ms), replicates transaction _inputs_ (asynchronously or via Paxos) rather than physical write effects |
  | **Scheduling Layer** | Executes ordered transactions deterministically | Strict 2PL with one ordering invariant: if `T_A` precedes `T_B` in the global sequence and both access record `R`, `T_A` MUST request and acquire its lock on `R` before `T_B` |
  | **Storage Layer** | Pluggable CRUD key-value/record store | Replicas apply identical deterministic execution plans, reaching identical states without distributed commit coordination |
  reads), Calvin runs an unreplicated _reconnaissance query_ first to discover
