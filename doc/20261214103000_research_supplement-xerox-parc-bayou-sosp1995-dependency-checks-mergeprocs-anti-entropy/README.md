# Research Supplement: Xerox PARC Bayou (Terry et al., SOSP 1995) -- Weakly Connected Replication & Conflict Resolution

- **Batch**: `21513-b153` (`code-producer-seat`)
- **Track / Cells**: Track A (`A202`-`A204`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Douglas B. Terry, Marvin M. Theimer, Karin Petersen, Alan J. Demers, Mike J. Spreitzer, and Carl H. Hauser, _"Managing Update Conflicts in Bayou, a Weakly Connected Replicated Storage System"_ (SOSP 1995; ACM SIGOPS OSR Vol. 29, No. 5, pp. 172-182; [UT Austin PDF](https://www.cs.utexas.edu/~lorenzo/corsi/cs380d/papers/p172-terry.pdf), [Papers We Love index](https://paperswelove.org/papers/managing-update-conflicts-in-bayou-a-weakly-connec-895bba0a/)).

## 2. System Model and Write Triples (`A202`)

Bayou targets mobile and intermittently connected workgroups where any replica must accept reads and writes locally without quorums, distributed locks, or synchronous primary reachability. Replicas propagate updates pairwise via **anti-entropy** and guarantee eventual convergence once updates stop.

Because storage-layer read/write timestamps cannot distinguish benign concurrent edits from true application conflicts (e.g., two non-overlapping calendar bookings vs double-booking the same room), every Bayou Write is a **triple**:

1. **Update**: The primary state mutation to apply if no conflict exists.
2. **Dependency check**: An application-supplied query and expected result evaluated against the replica's current database state every time the write is executed or re-executed.
3. **Merge procedure (`mergeproc`)**: Application-supplied conflict-resolution code invoked whenever the dependency check fails. A merge procedure must produce a deterministic replacement update (or record an application-visible error log entry) using only the current database state and the write's payload.

## 3. Tentative vs Committed Writes, Rollback/Replay & Stability (`A203`)

- **Tentative execution**: A newly accepted write is applied locally as _tentative_ and ordered by `(accept-timestamp, server-id)`. When pairwise anti-entropy delivers an earlier-ordered write from another server, the replica rolls back its tentative log, inserts the new write in order, and deterministically replays all subsequent writes (re-evaluating each dependency check and merge procedure).
- **Commitment and stability**: A write becomes **stable** (committed) once its position in the total order can never change, assigned a monotonically increasing Commit Sequence Number (CSN) by a designated primary replica.
- **Prefix property and log truncation**: Because committed writes obey the prefix property (knowing CSN `x` implies knowing all committed writes `< x`), a replica can checkpoint its committed database state as of its highest known CSN, discard committed log entries, and restrict rollback/replay strictly to the tentative tail.

## 4. Storage Engine Requirements & Operational Trade-Offs (`A204`)

- **Determinism and sandboxing**: Convergence requires every replica to compute identical results from the same ordered write log; non-deterministic merge procedures break replica equivalence, and buggy procedures require sandboxing so they cannot wedge a server.
- **Explicit tentative/committed UI exposure**: Applications must surface whether displayed data is tentative (subject to rollback/re-resolution) or committed so users are not misled by provisional state.
- **Undo/redo storage cost**: Each replica must support space-efficient write logging, fast undo/redo replay, and separate views of committed and tentative state.

## 5. Actionable Engineering & Lint Takeaways

1. **Enforce strict determinism and bounded execution on all conflict-resolution hooks**: Any CRDT/operational-merge or replayable command handler must depend solely on persisted state and command arguments (never wall-clock time, randomness, or external I/O).
2. **Expose tentative vs committed state explicitly in offline-first APIs**: Never silently present unconfirmed local writes as globally finalized.
3. **Separate committed checkpoints from tentative replay logs**: Bound rollback depth and recovery latency using a monotonic commit watermark (prefix property).

## 6. References

- [Terry et al., Managing Update Conflicts in Bayou (SOSP 1995 PDF)](https://www.cs.utexas.edu/~lorenzo/corsi/cs380d/papers/p172-terry.pdf)
- [Papers We Love: Managing Update Conflicts in Bayou](https://paperswelove.org/papers/managing-update-conflicts-in-bayou-a-weakly-connec-895bba0a/)
  This supplement synthesizes Douglas B. Terry, Marvin M. Theimer, Karin Petersen, Alan J. Demers, Mike J. Spreitzer, and Carl H. Hauser, _"Managing Update Conflicts in Bayou, a Weakly Connected Replicated Storage System"_ (SOSP 1995; ACM SIGOPS OSR Vol. 29, No. 5, pp. 172-182; [UT Austin PDF](https://www.cs.utexas.edu/~lorenzo/corsi/cs380d/papers/p172-terry.pdf), [Papers We Love index](https://paperswelove.org/papers/managing-update-conflicts-in-bayou-a-weakly-connec-895bba0a/)).
- **Tentative execution**: A newly accepted write is applied locally as _tentative_ and ordered by `(accept-timestamp, server-id)`. When pairwise anti-entropy delivers an earlier-ordered write from another server, the replica rolls back its tentative log, inserts the new write in order, and deterministically replays all subsequent writes (re-evaluating each dependency check and merge procedure).
