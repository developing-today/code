# Research Supplement: Calvin -- Fast Distributed Transactions for Partitioned Database Systems (SIGMOD 2012)

- **Batch**: `21513-b232` | **Track**: `A` (`A307`-`A309`)
- **Primary Source**: [Thomson et al., Calvin: Fast Distributed Transactions for Partitioned Database Systems (SIGMOD 2012)](https://cs.yale.edu/homes/thomson/publications/calvin-sigmod12.pdf)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. A307 -- Eliminating Two-Phase Commit via Deterministic Ordering

Traditional partitioned ACID databases run two-phase commit (2PC) at transaction end, holding locks across network round-trips and stalling on coordinator or participant crashes. Calvin (Thomson et al., SIGMOD 2012) flips the protocol: nodes agree on a **global serial order of transaction inputs before execution begins**, eliminating 2PC entirely for distributed ACID transactions.

- **Three-Layer Architecture**: Calvin layers cleanly atop a non-transactional CRUD storage engine via three separated layers:
  1. **Sequencing Layer**: Batches incoming transactions in short epochs (e.g., `10ms`), replicates the transaction input log across replication groups (asynchronously or via Paxos), and establishes a deterministic global order.
  2. **Scheduling Layer**: Orchestrates concurrent multi-threaded execution on each partition while guaranteeing equivalence to the sequencer's global serial order.
  3. **Storage Layer**: Stores partition records and serves local reads/writes.
- **No Nondeterministic Aborts**: Once a transaction is committed to the sequencer log, active replicas execute it deterministically to completion; if a node crashes mid-transaction, another replica in its replication group continues executing the same ordered stream and serves results while the failed node recovers later by replaying the input log from a checkpoint.

## 2. A308 -- Deterministic Locking and Five-Phase Execution

- **Deterministic Strict 2PL**: Each partition's scheduler acquires locks only for co-located keys, enforcing a single ordering invariant: if Transaction A precedes Transaction B in the global sequence and both request conflicting locks on key `k`, A MUST request (and be queued for) the lock on `k` before B. This prevents distributed deadlocks without deadlock detection or abort-retry loops.
- **Five-Phase Distributed Execution**:
  1. **Read/Write Set Analysis**: Identify local vs. remote read keys and participating partitions.
  2. **Local Reads**: Read all co-located keys after acquiring local locks.
  3. **Serve Remote Reads**: Forward local read results to active participant nodes that require them.
  4. **Collect Remote Reads**: Gather read results sent by peer partitions.
  5. **Execute & Apply Writes**: Run deterministic transaction logic and apply local writes.
- **Dependent Transactions (OLLA / Reconnaissance Queries)**: Transactions whose read/write sets depend on an initial lookup (e.g., secondary index scan) run an unreplicated **reconnaissance query** first to discover key locations, then submit the full transaction with discovered keys and re-validate that the reconnaissance read set did not change after acquiring locks.

## 3. A309 -- Disk-Resident Data, Checkpointing, and Spec-Gen Invariants

- **Disk Prefetching Trade-Off**: Because strict deterministic lock order amplifies contention if a transaction blocks on disk I/O while holding locks, Calvin's sequencer tracks memory-resident keys, issues asynchronous prefetch warmup requests, and artificially delays dispatching disk-bound transactions by estimated I/O latency -- trading added latency for reduced lock contention.
- **Zig-Zag Checkpointing without Physical REDO Logs**: Because deterministic input-log replay reconstructs exact state, Calvin avoids physical REDO logging and supports asynchronous transaction-consistent snapshots via a Zig-Zag variant (maintaining two copies plus two metadata bits per record around a virtual consistency point in the global order).
- **Spec-Gen Invariants**: Any formal model of Calvin-style deterministic transactions MUST verify: (1) total order agreement across all partition schedulers per epoch, (2) lock-request ordering matching the global sequence (guaranteeing deadlock freedom), (3) deterministic execution free of wall-clock or RNG divergence across replicas, and (4) reconnaissance re-validation aborting/retrying cleanly when secondary-index keys mutate.
