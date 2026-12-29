# Track A Supplement (A103-A105): Raft Log Compaction, Independent Snapshotting & InstallSnapshot RPC

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems & Consensus) -- `A103`, `A104`, `A105`
- **Created**: 2026-12-12T21:27:00Z

## 1. Scope & Motivation

In Raft (Ongaro & Ousterhout, Extended Version, 2014), an unbounded replicated
log would exhaust disk space and slow crash recovery indefinitely. Raft bounds
log growth through **independent snapshotting** on each server and uses the
**`InstallSnapshot` RPC** to bring severely lagging or newly joining followers
up to date when the leader has already discarded the log entries they need.

## 2. Independent Snapshotting & Snapshot Metadata (`A103`)

Each Raft server independently snapshots its applied state machine covering
only **committed** entries, then truncates all log entries up through the
snapshot boundary and deletes any older snapshot:

| Snapshot Field                   | Purpose                                                                                                                           |
| -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| **State Machine State**          | Serialized deterministic state after applying all committed entries through `lastIncludedIndex`                                   |
| **`lastIncludedIndex`**          | Index of the last log entry replaced by the snapshot; anchors `AppendEntries` `prevLogIndex` consistency check for the next entry |
| **`lastIncludedTerm`**           | Term of `lastIncludedIndex`; anchors `AppendEntries` `prevLogTerm` consistency check                                              |
| **Latest Cluster Configuration** | Membership configuration as of `lastIncludedIndex`, required so cluster membership changes remain consistent across compaction    |

## 3. `InstallSnapshot` RPC & Chunked Follower Installation (`A104`)

When a follower's `nextIndex` falls behind the leader's compacted log prefix,
the leader streams its latest snapshot in ordered chunks via `InstallSnapshot`:

- **RPC Arguments**: `term`, `leaderId`, `lastIncludedIndex`,
  `lastIncludedTerm`, `offset` (byte offset in snapshot file), `data[]` (chunk
  bytes), and `done` (`true` on final chunk).
- **Election Timer Reset**: Splitting snapshots into chunks gives the follower
  a sign of life on every chunk so it resets its election timer and avoids
  spurious leader elections during large transfers.
- **Receiver Rules (Final Chunk, `done == true`)**:
  1. Reject immediately if `term < currentTerm`.
  2. Create a new snapshot file on `offset == 0`, write chunk bytes at
     `offset`, and wait for remaining chunks while `done == false`.
  3. On `done == true`, atomically save the snapshot and discard any existing
     or partial snapshot with a smaller index.
  4. **Prefix vs Full-Log Discard**: If an existing local log entry matches
     both `lastIncludedIndex` and `lastIncludedTerm` (for example, due to
     retransmission of an older prefix), retain all log entries _following_
     that index and reply. Otherwise, **discard the entire local log** and
     reset the state machine (and cluster configuration) from the snapshot.

## 4. Operational Trade-Offs & Copy-on-Write (`A105`)

- **Snapshot Frequency vs I/O Overhead**: Snapshotting too frequently wastes
  disk bandwidth and CPU; snapshotting too rarely inflates storage usage and
  replay time on restart. A common trigger is a fixed log byte threshold.
- **Non-Blocking Snapshots**: Writing large snapshots synchronously stalls
  client operations. State machines avoid pauses either by using copy-on-write
  data structures (or OS `fork()` copy-on-write) or LSM-tree storage engines
  that expose consistent point-in-time iterators under the same snapshot
  interface.

## 5. Primary References

- Ongaro, D., & Ousterhout, J. -- In Search of an Understandable Consensus Algorithm (Extended Version, Section 7 & Figure 13, 2014):
  https://raft.github.io/raft.pdf
