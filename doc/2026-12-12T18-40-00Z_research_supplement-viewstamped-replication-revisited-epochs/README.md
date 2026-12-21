# Track A Supplement (A97-A99): Viewstamped Replication Revisited (View Changes, Nonce Recovery & Epoch Reconfiguration)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems & Consensus) -- `A97`, `A98`, `A99`
- **Created**: 2026-12-12T18:40:00Z

## 1. Scope & Motivation

Viewstamped Replication Revisited (Liskov & Cowling, MIT CSAIL 2012) presents a
clean, self-contained crash-fault-tolerant state-machine replication protocol
for asynchronous networks. Using `2f + 1` replicas to tolerate `f` crash
failures, VR eliminates mandatory disk writes during normal operation by
relying on replicated memory state plus a nonce-based recovery protocol, and
introduces epoch-driven cluster reconfiguration.

## 2. Normal Operation & View Changes (`A97`)

| Protocol Phase       | Key Messages                                                       | Quorum / Selection Rule                                                                                                                                                                                                                    |
| -------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Normal Operation** | `REQUEST` -> `PREPARE` -> `PREPAREOK` -> `COMMIT` (or piggybacked) | Primary assigns `op-number`, logs `(v, n)`, waits for `f` `PREPAREOK` replies (giving `f + 1` replicas including primary) before executing and replying                                                                                    |
| **View Change**      | `STARTVIEWCHANGE` -> `DOVIEWCHANGE` -> `STARTVIEW`                 | Deterministic **round-robin** primary selection (`view-number mod N`); new primary collects `f + 1` `DOVIEWCHANGE` messages (including itself), picks the log with the highest `(last-normal-view, op-number)`, and broadcasts `STARTVIEW` |
| **Recovery**         | `RECOVERY(i, x)` -> `RECOVERYRESPONSE(v, x, ...)`                  | Recovering node sends fresh nonce `x`, waits for `f + 1` responses including one from the current primary (carrying log/commit state), avoiding stale replays without local disk persistence                                               |

- **Viewstamp Identity**: Every operation is uniquely identified by its
  `viewstamp = (view-number, op-number)`, providing a total order across view
  changes.
- **No Leader-Election Contention**: Because the next primary is fixed
  round-robin by configuration order, VR avoids split-vote election races
  during view transitions (if the chosen primary is also crashed, backups time
  out and advance to `v + 1`).

## 3. Reconfiguration via Epochs & Witness Optimization (`A98`)

- **Epoch Transitions**: Membership changes (adding, removing, or replacing
  replicas, or changing `f`) are ordered as normal log entries via a
  `RECONFIGURATION` request:
  1. Primary logs the new configuration and epoch `e + 1` and replicates via
     `PREPARE` / `PREPAREOK` in the old epoch `e`.
  2. Once `f` `PREPAREOK` replies arrive from the old group, the primary
     commits and sends `START-EPOCH` to the new group members, resetting
     `view-number` to `0` in epoch `e + 1`.
  3. New replicas fetch missing state via `GETSTATE` / `NEWSTATE` before
     processing epoch `e + 1` requests, while old replicas stop processing
     requests once they learn of the new epoch.
- **Witness Replicas (Harp Optimization)**: To cut storage/execution cost, a
  deployment can run `f + 1` full active replicas plus `f` lightweight
  _witness_ replicas that do not execute requests during normal operation but
  participate in view changes and recovery to maintain `2f + 1` fault tolerance.

## 4. Operational Trade-Offs & Comparison (`A99`)

- **Diskless vs Disk-Backed Recovery**: VR's nonce-based `RECOVERY` avoids
  fsync latency on the critical path, but assumes correlated simultaneous
  crashes of more than `f` replicas do not occur (a full-cluster power loss
  without disk persistence loses uncommitted/in-memory state unless paired with
  UPS or battery-backed logs).
- **Client Table Deduplication**: Each replica maintains a `client-table`
  mapping each client ID to its latest `request-number` and cached reply,
  ensuring exactly-once execution semantics across retries and view changes.

## 5. Primary References

- Liskov, B. & Cowling, J. -- Viewstamped Replication Revisited (MIT-CSAIL-TR-2012-021, July 2012):
  https://sands.kaust.edu.sa/classes/CS240/F21/papers/vr-revisited.pdf
- Adrian Colyer (the morning paper) -- Viewstamped Replication Revisited (March 2015):
  https://blog.acolyer.org/2015/03/06/viewstamped-replication-revisited/
