# Research Supplement: Viewstamped Replication Revisited (Liskov & Cowling, 2012)

- **Track / Cells**: Track A (`A430`-`A432`)
- **Batch**: `21513-b324`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [Viewstamped Replication Revisited (Liskov & Cowling, MIT-CSAIL-TR-2012-021)](https://sands.kaust.edu.sa/classes/CS240/F21/papers/vr-revisited.pdf)
  - [The Morning Paper: Viewstamped Replication Revisited](https://blog.acolyer.org/2015/03/06/viewstamped-replication-revisited/)

## 1. System Model and Replica Groups

Viewstamped Replication (VR) is a crash-fault-tolerant state machine replication protocol for asynchronous networks. A replica group of **`2f + 1` replicas** tolerates up to **`f` crash failures** while preserving safety and liveness.

- **Quorum Intersection**: Operations commit and view changes succeed on quorums of **`f + 1` replicas**, guaranteeing a non-empty intersection between any committed quorum and any subsequent view-change quorum.
- **Deterministic Primary Selection**: Replicas are ordered by IP address (replica 1 has the smallest IP), and the primary is chosen **round-robin** as the view number advances -- requiring no randomized election timers.
- **Diskless Persistence**: Unlike traditional WAL-first designs, VR Revisited does not require synchronous disk writes on the normal path; instead it relies on replicated in-memory state across the `f + 1` quorum and a nonce-protected recovery protocol.

## 2. Replica State and Normal Operation

Each replica tracks its sorted configuration, replica number, current `view-number`, `status` (`normal`, `view-change`, or `recovering`), an append-only `log` indexed by `op-number`, and `commit-number` (the highest committed `op-number`).

Normal-case execution proceeds in three steps:

1. **Prepare**: The primary assigns the next `op-number`, appends the client request to its log, and sends `Prepare(view-number, op-number, message, commit-number)` to all backups (piggybacking `commit-number`).
2. **PrepareOK**: Each backup waits until it has processed all prior operations (catching up via state transfer if behind), appends the entry to its log, and replies `PrepareOK`.
3. **Commit and Reply**: Once the primary collects **`f` `PrepareOK` messages** (forming an `f + 1` quorum with itself), it advances `commit-number`, executes the deterministic up-call on the service state machine, and returns the reply to the client. Backups execute committed operations upon learning the updated `commit-number` without replying to the client.

## 3. View Change Protocol

When backups suspect primary failure via timeout, they increment the view number and run a three-phase view change:

1. **`StartViewChange`**: Backups broadcast `StartViewChange` for the new view.
2. **`DoViewChange`**: After receiving `f` `StartViewChange` messages, each replica sends `DoViewChange` (including its log and latest normal view metadata) to the deterministic new primary.
3. **`StartView`**: Once the new primary collects `f` `DoViewChange` messages (plus its own state), it selects the most up-to-date log (highest normal view, then highest `op-number`), sets status to `normal`, and broadcasts `StartView` to the group.

## 4. Recovery and Optimizations

- **Recovery Protocol**: A crashed-and-restarted node enters `recovering` status, sends a `Recovery` message carrying a fresh nonce, and waits for **`f + 1` `RecoveryResponse` messages** matching that nonce, **including one from the current primary** (which supplies the authoritative log/state; backups send nonce acknowledgements). Checkpoints bound log transfer length.
- **Witnesses (Section 6.1)**: Adapted from Harp, a group of `2f + 1` nodes can consist of **`f + 1` active replicas** (which execute operations and hold application state, always including the primary) and **`f` witnesses** (which participate in view changes and quorums without executing the application state machine).
- **Reconfiguration**: Membership changes move the cluster between epochs; state can be pre-warmed on incoming nodes before the epoch switch to minimize request-acceptance downtime.
