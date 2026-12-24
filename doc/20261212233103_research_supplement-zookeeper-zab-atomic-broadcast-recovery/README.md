# Track A Supplement (A109-A111): ZooKeeper Atomic Broadcast (ZAB) -- zxid Epochs, Recovery & Broadcast

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems, Consensus, Replication & Coordination) -- `A109`, `A110`, `A111`
- **Created**: 2026-12-12T23:31:00Z

## 1. Scope & Motivation

ZooKeeper implements a primary-backup state machine where the primary executes
client writes and propagates **incremental state deltas** (idempotent
transactions) to backups. Because incremental state changes depend causally on
earlier state changes, general single-decree consensus is insufficient on its
own; ZooKeeper Atomic Broadcast (ZAB; Junqueira, Reed, and Serafini, DSN 2011)
is a crash-recovery atomic broadcast protocol tailored to preserve **primary
order** across leader failovers.

## 2. `zxid` Ordering & Core Guarantees (`A109`)

Every proposal carries a globally unique 64-bit transaction identifier (`zxid`)
split into two 32-bit fields: `(epoch, counter)`.

| Property                   | Definition in ZAB                                                                                                     | Mechanism                                                                       |
| -------------------------- | --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| **Reliable Delivery**      | If a message `m` is delivered by one server, it is eventually delivered by all non-faulty servers                     | Quorum replication (`n/2 + 1`) + crash-recovery synchronization                 |
| **Total Order**            | If `a` is delivered before `b` by one server, every server delivers `a` before `b`                                    | Strict monotonic `zxid` `(epoch, counter)` ordering                             |
| **Causal / Primary Order** | If `b` is proposed after `a` was delivered by the sender, or proposed after `a` by the same primary, `a` precedes `b` | FIFO TCP channels + single active primary per epoch + recovery prefix invariant |

- **Epoch Bump on Failover**: Each new leader increments the upper 32-bit
  `epoch` and resets the lower 32-bit `counter`, ensuring no two proposals ever
  share a `zxid`.

## 3. Leader Activation (Recovery) vs Active Messaging (Broadcast) (`A110`)

ZAB operates holistically on the **stream of proposals** rather than independent
per-slot consensus instances:

1. **Leader Activation (Discovery & Synchronization)**:
   - A prospective leader is chosen such that it has observed the **highest
     `zxid`** among a quorum of followers (preventing committed transactions
     from being lost).
   - Before accepting new client writes, the leader synchronizes followers with
     its history (via diff, truncation of uncommitted suffix proposals from dead
     epochs, or snapshot transfer) and commits a `NEW_LEADER` proposal across a
     quorum.
2. **Active Messaging (Two-Phase Broadcast)**:
   - Over **FIFO channels**, the leader streams proposals in receipt order.
   - Followers write each proposal to non-volatile storage in order and return
     `ACK` in order. Because channels are FIFO, durably logging `m` implies all
     preceding proposals are also durable.
   - Once a quorum `ACK`s `m`, the leader broadcasts `COMMIT` in order, and
     followers deliver `m` to the state machine in order.

## 4. Fuzzy Snapshots, Idempotency & Paxos Contrast (`A111`)

- **Fuzzy Snapshots & Idempotent Deltas**: ZooKeeper takes snapshots
  asynchronously while writes continue; the snapshot filename records the
  starting committed `zxid`, so the file may include a partial subset of later
  updates ("fuzzy snapshot"). Recovery replays the transaction log from that
  `zxid` forward, which is safe specifically because ZooKeeper state transitions
  are **idempotent** (`setData` / versioned tree updates rather than non-idempotent
  relative increments).
- **ZAB vs Multi-Paxos**: Standard Multi-Paxos allows out-of-order slot
  proposals and commits across concurrent slots and permits a new leader to
  propose values for gaps without enforcing primary causal order across epochs.
  ZAB trades slot-level parallelism for strict FIFO prefix commitment and
  primary-order recovery, matching ZooKeeper's sequential incremental state
  updates.

## 5. Primary References

- Junqueira, F. P., Reed, B. C., & Serafini, M. (2011) -- _Zab: High-performance broadcast for primary-backup systems_ (IEEE/IFIP DSN 2011):
  https://www.semanticscholar.org/paper/Zab%3A-High-performance-broadcast-for-primary-backup-Junqueira-Reed/b02c6b00bd5dbdbd951fddb00b906c82fa80f0b3
- Apache ZooKeeper Documentation -- ZooKeeper Internals (Atomic Broadcast):
  https://zookeeper.apache.org/doc/r3.4.13/zookeeperInternals.html
- Apache ZooKeeper Administrator's Guide (Fuzzy Snapshots & `zxid`):
  https://zookeeper.apache.org/doc/r3.8.7/zookeeperAdmin.html
