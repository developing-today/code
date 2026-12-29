# Research Supplement: FoundationDB -- Unbundled Architecture, OCC & Deterministic Simulation

- **Batch**: `21513-b115` (`code-producer-seat`)
- **Track / Cells**: Track A (`A151`-`A153`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the unbundled transaction architecture, lock-free strict serializability protocol, failure-recovery philosophy, and deterministic simulation testing methodology from [FoundationDB: A Distributed Unbundled Transactional Key Value Store (SIGMOD 2021)](https://www.foundationdb.org/files/fdb-paper.pdf).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Unbundled Control/Data Plane & Lock-Free OCC + MVCC

- **Divide-and-Conquer Separation**: FoundationDB decouples its in-memory transaction management system (write path: Proxies, Resolvers, Transaction Logs) from its distributed storage layer (read path: StorageServers) so read and write capacity scale independently, while a minimal ordered key-value API (`get`, `set`, `getRange`, `clear`) lets higher-level data models live as stateless layers.
- **Strict Serializability via MVCC + OCC**: Transactions read a consistent MVCC snapshot from StorageServers without acquiring locks. At commit time, partitioned **Resolvers** execute a lock-free read-write conflict check against an in-memory `lastCommit` history of recently modified key ranges; a transaction commits only if all involved Resolvers admit it (a single-threaded Resolver sustains ~280K TPS in micro-benchmarks).
- **Storage Engine Split**: StorageServers combine an unversioned SQLite B-tree with an in-memory multi-versioned redo log; only mutations aging out of the MVCC window are flushed to SQLite, making rollback simply discarding in-memory versions.

### 2.2 Proactive Failure Recovery & Deterministic Simulation

- **Make Failure a Common Case**: Rather than masking every failure via quorums along complex steady-state code paths, the transaction system eagerly detects failures and proactively shuts down to trigger a single unified **recovery path** (reconfiguring the transaction system in typically under 5 seconds in production clusters). Coordinators run a Disk Paxos group to elect a single `ClusterController` and persist cluster configuration.
- **Deterministic Simulation Testing**: FDB runs its production distributed database code inside a single-threaded, randomized, deterministic simulator that injects network partitions, message drops, clock skew, and disk faults -- making every discovered distributed bug 100% reproducible from a random seed.

## 3. Architecture & Operational Guardrails

| Hazard                                                        | Root Cause                                                                                | Guardrail                                                                                                                           |
| ------------------------------------------------------------- | ----------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| High abort rates on hot keys under OCC                        | Contended transactions conflict at Resolvers over the same read/write key ranges          | Shard hot counters or use atomic mutation operations / conflict-range minimization when designing FDB layers                        |
| Long-running transactions exceeding MVCC window               | StorageServers retain recent multi-version history only for a bounded window (~5 seconds) | Keep transactions short and idempotent; paginate large range scans across multiple bounded transactions                             |
| Untested recovery edge cases causing split-brain or data loss | Treating failure recovery as a rare cold path untested under fault injection              | Unify failure handling into a single fast recovery path and continuously exercise it under deterministic fault-injection simulation |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [FoundationDB: A Distributed Unbundled Transactional Key Value Store -- SIGMOD 2021 (PDF)](https://www.foundationdb.org/files/fdb-paper.pdf)
- [FoundationDB Papers Accepted to SIGMOD '21 -- FoundationDB Blog](https://www.foundationdb.org/blog/fdb-paper/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | High abort rates on hot keys under OCC | Contended transactions conflict at Resolvers over the same read/write key ranges | Shard hot counters or use atomic mutation operations / conflict-range minimization when designing FDB layers |
  | Long-running transactions exceeding MVCC window | StorageServers retain recent multi-version history only for a bounded window (~5 seconds) | Keep transactions short and idempotent; paginate large range scans across multiple bounded transactions |
  | Untested recovery edge cases causing split-brain or data loss | Treating failure recovery as a rare cold path untested under fault injection | Unify failure handling into a single fast recovery path and continuously exercise it under deterministic fault-injection simulation |
