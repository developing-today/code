# Research Supplement: Spanner -- Google's Globally-Distributed Database (OSDI 2012) (A313-A315)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track A (`A313`-`A315`)
- **Batch / Seat**: `21513-b236` (`offset-producer-seat`)
- **Primary Sources**:
  - Corbett et al., "Spanner: Google's Globally-Distributed Database", 10th USENIX Symposium on Operating Systems Design and Implementation (OSDI '12), pp. 251-264: https://www.usenix.org/system/files/conference/osdi12/osdi12-final-16.pdf
  - Google Research publication record: https://research.google/pubs/spanner-googles-globally-distributed-database-2/
  - Google Cloud Spanner TrueTime and external consistency documentation: https://docs.cloud.google.com/spanner/docs/true-time-external-consistency

## 1. Storage and Replication Architecture

Spanner is a scalable, multi-version, globally-distributed, synchronously-replicated database organized into administrative deployment units called **zones** (the unit across which data can be replicated). Unlike Bigtable's single-versioned key-value model, each Spanner tablet implements a multi-version bag of mappings `(key:string, timestamp:int64) -> string` replicated across Paxos state machines, supporting schematized tables with versioned rows and columns.

## 2. TrueTime API and Bounded Clock Uncertainty

TrueTime explicitly exposes clock uncertainty rather than returning a point timestamp:

- **Interval representation**: `TT.now()` returns a `TTinterval` (`[earliest, latest]` of type `TTstamp`) guaranteed to contain the absolute time `t_abs(e_now)` at which `TT.now()` was invoked (`tt.earliest <= t_abs(e_now) <= tt.latest`).
- **Error bound**: The instantaneous error bound `epsilon` is half the interval width; the time epoch follows UNIX time with leap-second smearing.
- **Dual time references**: TrueTime relies on two independent hardware references -- **GPS receivers** and **atomic clocks** -- because they exhibit different failure modes (for example, antenna or satellite faults vs. local oscillator drift).

## 3. External Consistency, Disjoint Leases, and Commit Wait

Spanner enforces two core invariants over Paxos leader timestamps:

1. **Disjointness and monotonicity**: Paxos leader leases are disjoint in absolute time. Each leader tracks `s_max`, the maximum timestamp it has assigned; before abdicating by releasing followers from their lease votes, a leader must wait until `TT.after(s_max)` holds so the next leader's timestamps are strictly greater.
2. **External consistency (linearizability of transactions)**: If the start of transaction `T2` occurs after the commit of transaction `T1` in real time, then `T2`'s commit timestamp must be strictly greater than `T1`'s commit timestamp.
3. **Commit wait**: To uphold external consistency without global lock coordination on reads, the coordinator waits until `TT.after(s)` is true before releasing locks and reporting commit to the client. This commit wait typically takes a few milliseconds and is overlapped with replica communication to minimize added latency.

## 4. Safe Time (`t_safe`) and Lock-Free Reads

Every replica maintains a **safe time** `t_safe = min(t_Paxos_safe, t_TM_safe)` representing the maximum timestamp at which the replica is known to be up-to-date. Any replica can satisfy a read at timestamp `t` locally as soon as `t <= t_safe`.

- **Lock-free read-only transactions**: Execute at a chosen timestamp without acquiring locks, avoiding read-write blocking even across multiple shards.
- **Strong reads**: Observe all transactions that committed before the read started, completing in a single round of communication without blocking concurrent writes.
- **Stale reads and atomic schema changes**: Reads in the past access immutable historical versions without blocking writes, and distributed schema changes can agree on a future timestamp with zero extra coordination rounds.

## 5. Spec-Gen Design Implications

1. **Uncertainty as a first-class contract**: Distributed transaction specs that promise external consistency must either model bounded clock uncertainty (`epsilon`) explicitly or fall back to causal/coordinator-serialized timestamps.
2. **Commit-wait latency budgeting**: Write-path latency budgets must account for `2 * epsilon` commit-wait overhead and its overlap with Paxos/2PC network round trips.
3. **Read-only isolation**: Prefer MVCC timestamp-bound read-only transactions over locking reads whenever replica `t_safe` tracking is available.
