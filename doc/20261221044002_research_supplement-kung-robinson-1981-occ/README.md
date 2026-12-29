# Research Supplement: Kung & Robinson (1981) -- Optimistic Concurrency Control

- **Batch**: `21513-b475` (`offset-producer-seat`, Track A: `A631-A633`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - H. T. Kung and J. T. Robinson, "On Optimistic Methods for Concurrency Control," _ACM Transactions on Database Systems (TODS)_, Vol. 6, No. 2, pp. 213-226, June 1981: https://doi.org/10.1145/319566.319567
  - Semantic Scholar record: https://www.semanticscholar.org/paper/On-optimistic-methods-for-concurrency-control-Kung-Robinson/b9b2e39c26f9870491bb770e4608fcd197d34edb

## Overview

Kung and Robinson (1981) introduced optimistic concurrency control (OCC) as a nonlocking alternative to two-phase locking for database systems where data contention is low. Instead of acquiring locks before every read or write, transactions execute freely against local copies and verify serializability only at commit time.

## Three-Phase Transaction Lifecycle

1. **Read Phase**: The transaction reads shared objects into private workspace copies and performs all computations and tentative writes locally, recording its read-set and write-set without modifying global state.
2. **Validation Phase**: Before committing, the transaction receives a commit/validation timestamp (transaction number) and checks whether its read-set intersects the write-sets of transactions that committed concurrently since it began reading.
3. **Write Phase**: If validation succeeds, the transaction's private writes are applied to the global database; if validation fails, the local workspace is discarded and the transaction aborts and restarts.

## Validation Families and Correctness

- **Serial Validation**: Executes the validation and write phases inside a single critical section, guaranteeing that no other transaction can modify shared state between checking the read-set and installing the write-set (preventing TOCTOU races).
- **Parallel Validation**: Allows multiple transactions to validate concurrently by tracking the set of active validating/writing transactions and checking read-set/write-set overlap against both recently committed and concurrently writing transactions.
- **Starvation and Contention**: Because OCC eliminates lock-table overhead and deadlocks, it excels in read-heavy or low-conflict workloads, but high write contention can cause repeated aborts ("livelock") unless bounded by fallback locking or backoff.

## Relevance to `developing-today/code`

- **Versioned Document and State Updates**: Optimistic compare-and-swap / revision-checked mutations mirror the Read-Validate-Write pattern, avoiding distributed lock management when concurrent edits to the same key are rare.
- **Atomicity Boundary**: Implementations must keep validation and commit visibility atomic (or track in-flight committers under parallel validation) so stale reads cannot slip past conflict detection.
