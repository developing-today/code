# Track A Supplement (A94-A96): Raft Linearizable Reads -- Log-Routed, ReadIndex & LeaseRead

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems & Consensus) -- `A94`, `A95`, `A96`
- **Created**: 2026-12-12T17:34:00Z

## 1. Scope & Motivation

In Raft, a leader cannot safely serve a linearizable read directly from its
local state machine: if a network partition isolates the old leader while the
majority elects a new leader and commits newer writes, the partitioned old
leader would return stale data before its heartbeat timeout expires. Three
standard techniques preserve linearizability with distinct latency, disk, and
clock assumptions.

## 2. Comparing Raft Linearizable Read Strategies (`A94`)

| Strategy            | Disk / Log Overhead                              | Network Round-Trips                | Clock Assumption                                                              |
| ------------------- | ------------------------------------------------ | ---------------------------------- | ----------------------------------------------------------------------------- |
| **Log-Routed Read** | High (appends & fsyncs a read entry to Raft WAL) | 1 AppendEntries quorum RTT         | None (purely asynchronous safety)                                             |
| **`ReadIndex`**     | **Zero** (no WAL write)                          | 1 batched heartbeat quorum RTT     | None (purely asynchronous safety)                                             |
| **`LeaseRead`**     | **Zero** (no WAL write)                          | **Zero** during valid lease window | **Bounded clock drift** (unsafe under severe clock skew or long GC/VM pauses) |

## 3. `ReadIndex` Protocol & Linearizable Follower Reads (`A95`)

Used by production systems such as `etcd` and `SOFAJRaft`:

1. **Snapshot Commit Index**: Upon receiving a read request, the leader records
   its current `commitIndex` into a local variable `ReadIndex` (requiring that
   the leader has committed at least one entry in its current term, e.g., a
   no-op entry on election).
2. **Confirm Leadership via Heartbeat Quorum**: The leader broadcasts a
   heartbeat round (batching concurrent read requests into a single round) and
   waits for acknowledgments from a majority of nodes to prove it has not been
   deposed at the moment `ReadIndex` was captured.
3. **Wait for Local Application**: The leader waits until its state machine's
   `appliedIndex >= ReadIndex`, then executes the read locally and returns the
   result.
4. **Follower Reads**: A follower can also serve linearizable reads by asking
   the leader for a fresh `ReadIndex` (steps 1-2 on the leader), waiting until
   the follower's own `appliedIndex >= ReadIndex`, and reading locally --
   offloading read CPU/memory from the leader while preserving strict
   linearizability.

## 4. `LeaseRead` & Bounded-Clock-Drift Risks (`A96`)

- **How Leader Leases Work**: Combining `CheckQuorum` with a lease duration
  strictly shorter than the election timeout, the leader tracks the timestamp
  of its last quorum heartbeat and serves reads locally with zero network RTT
  while the lease has not expired (knowing no other node can win an election
  before the election timeout elapses).
- **Safety Caveat**: Lease safety depends directly on bounded monotonic clock
  drift across nodes and bounded process pause durations. A VM live migration,
  stop-the-world GC pause, or kernel clock jump on the leader can cause the
  leader to believe its lease is still valid after a new leader has already
  been elected and committed writes. Systems requiring partition-proof
  linearizability without clock assumptions default to `ReadIndex`.

## 5. Primary References

- Pierre Zemb -- Diving into etcd's Linearizable Reads (`ReadIndex` & Stale Leader Partition Analysis):
  https://pierrezemb.fr/posts/diving-into-etcd-linearizable/
- arXiv (2026) -- Ditto: Generalized Reconfigurable Linearizable Reads (citing Ongaro 2014 Raft `ReadIndex` & Leader Leases):
  https://arxiv.org/html/2610.00702v1
- Alibaba Cloud Community -- Raft and SOFAJRaft (`ReadIndex`, Follower Reads & `LeaseRead`):
  https://www.alibabacloud.com/blog/598080
  | Strategy | Disk / Log Overhead | Network Round-Trips | Clock Assumption |
  | --- | --- | --- | --- |
  | **Log-Routed Read** | High (appends & fsyncs a read entry to Raft WAL) | 1 AppendEntries quorum RTT | None (purely asynchronous safety) |
  | **`ReadIndex`** | **Zero** (no WAL write) | 1 batched heartbeat quorum RTT | None (purely asynchronous safety) |
  | **`LeaseRead`** | **Zero** (no WAL write) | **Zero** during valid lease window | **Bounded clock drift** (unsafe under severe clock skew or long GC/VM pauses) |
