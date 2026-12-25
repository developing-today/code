# Research Supplement: Google Percolator -- Distributed Transactions, Timestamp Oracle & Primary Locks

- **Batch**: `21513-b108` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A142`-`A144`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the cross-row ACID snapshot-isolation transaction protocol and incremental notification architecture from [Large-scale Incremental Processing Using Distributed Transactions and Notifications (Peng & Dabek, OSDI 2010)](https://www.usenix.org/legacy/event/osdi10/tech/full_papers/Peng.pdf).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Timestamp Oracle & Snapshot Isolation

- **Strictly Increasing Timestamps**: A cluster-wide **Timestamp Oracle** issues strictly increasing timestamps (`start_ts` at transaction start, `commit_ts` at commit time) so every transaction reads a consistent snapshot at `start_ts` and publishes writes atomically at `commit_ts`.
- **Bigtable Single-Row Atomicity Foundation**: Percolator layers multi-row, cross-table ACID snapshot-isolation transactions on top of Bigtable's single-row atomic operations without adding a central transaction manager.

### 2.2 Two-Phase Commit with Primary & Secondary Locks

1. **Prewrite Phase**: The client selects one mutation as the **primary** and all other mutations as **secondaries**. For each cell, it checks for write-write conflicts (any write after `start_ts`) or existing locks, writes data at `start_ts`, and places a lock. Each secondary lock stores a pointer to the **primary lock** location.
2. **Commit Phase (Atomic Commit Point)**: After all prewrites succeed, the client fetches `commit_ts` from the Timestamp Oracle and atomically replaces the **primary lock** with a commit write record at `commit_ts`. That single Bigtable row mutation is the transaction's linearization/commit point.
3. **Asynchronous Secondary Cleanup & Lazy Roll-Forward**: Once the primary is committed, secondary locks are converted to write records asynchronously. If a concurrent reader encounters a stale secondary lock from a crashed client, it inspects the primary lock's status to decide whether to roll forward (primary committed) or roll back (primary absent/expired).

### 2.3 Dirty-Notification Scanning

To support incremental observers triggered by column updates without full-table scans, Percolator pairs dirty-column markers with a lightweight lock service that coordinates worker scans over pending notifications.

## 3. Architecture & Operational Guardrails

| Hazard                                        | Root Cause                                                                               | Guardrail                                                                                                                               |
| --------------------------------------------- | ---------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Split-brain commit/abort on client crash      | Secondary locks remain present after the coordinator client dies mid-commit              | Always designate a single primary lock as the atomic commit point; resolve orphaned secondary locks strictly by checking primary status |
| Snapshot anomalies from clock skew            | Using unsynchronized local wall clocks instead of a monotonic oracle                     | Obtain both `start_ts` and `commit_ts` from a strictly increasing Timestamp Oracle                                                      |
| Write-skew anomalies under snapshot isolation | Snapshot isolation prevents write-write conflicts but not disjoint-key read-write cycles | Promote invariants requiring serializability onto a shared key/row write or explicit lock                                               |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Large-scale Incremental Processing Using Distributed Transactions and Notifications -- Peng & Dabek (OSDI 2010)](https://www.usenix.org/legacy/event/osdi10/tech/full_papers/Peng.pdf)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Split-brain commit/abort on client crash | Secondary locks remain present after the coordinator client dies mid-commit | Always designate a single primary lock as the atomic commit point; resolve orphaned secondary locks strictly by checking primary status |
  | Snapshot anomalies from clock skew | Using unsynchronized local wall clocks instead of a monotonic oracle | Obtain both `start_ts` and `commit_ts` from a strictly increasing Timestamp Oracle |
  | Write-skew anomalies under snapshot isolation | Snapshot isolation prevents write-write conflicts but not disjoint-key read-write cycles | Promote invariants requiring serializability onto a shared key/row write or explicit lock |
