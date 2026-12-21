# Track A Supplement (A112-A114): Spanner TrueTime API, Commit Wait & External Consistency

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems, Consensus, Replication & Coordination) -- `A112`, `A113`, `A114`
- **Created**: 2026-12-13T00:40:00Z

## 1. Scope & Motivation

Globally distributed databases typically face a sharp trade-off between
strict external consistency (linearizability across independent shards) and
cross-datacenter coordination latency. Google Spanner (Corbett et al., OSDI 2012) resolves this by **reifying clock uncertainty** directly in a hardware-backed
time API -- **TrueTime** -- so transaction protocols can turn bounded physical
clock error into globally ordered commit timestamps and lock-free read-only
snapshots.

## 2. The TrueTime API (`A112`)

Rather than returning a single wall-clock timestamp, TrueTime returns an
explicit uncertainty interval `[earliest, latest]` guaranteed to contain the
true absolute time `t_abs` (with half-width `epsilon`):

| Method         | Return Value                     | Semantics                                                        |
| -------------- | -------------------------------- | ---------------------------------------------------------------- |
| `TT.now()`     | `TTinterval: [earliest, latest]` | Returns an interval guaranteed to contain current absolute time  |
| `TT.after(t)`  | `bool`                           | `true` if `t` has definitely passed (`t < TT.now().earliest`)    |
| `TT.before(t)` | `bool`                           | `true` if `t` has definitely not arrived (`t > TT.now().latest`) |

- **Design Principle**: Making clock uncertainty an explicit first-class type
  lets upper-layer protocols pay the uncertainty bound directly as latency
  rather than suffering silent linearizability violations under clock skew.

## 3. Commit Wait & External Consistency (`A113`)

Spanner combines strict two-phase locking (2PL) with Paxos replication and
two-phase commit (2PC) for read-write transactions:

1. **Start & Timestamp Assignment**: While holding all write locks (after
   prepare), the coordinator selects a commit timestamp `s >= TT.now().latest`
   (and greater than all participant prepare timestamps).
2. **Commit Wait**: Before releasing locks or returning commit success to the
   client, the coordinator waits until `TT.after(s)` is `true` (i.e.,
   `TT.now().earliest > s`, waiting roughly `2 * epsilon` in the worst case).
3. **External Consistency Invariant**: Because any subsequent transaction `T2`
   that begins in real time after `T1` commits observes `TT.now().latest >=
TT.now().earliest > s_1`, `T2` is strictly guaranteed `s_2 > s_1`, ensuring
   **timestamp order equals real-time commit order** across all shards.

## 4. Lock-Free Read-Only Transactions & Safe Time (`A114`)

- **Safe Time (`t_safe`)**: Each replica tracks `t_safe = min(t_Paxos, t_TM)`,
  the highest timestamp at which no future transaction can write at that
  replica.
- **Non-Blocking Reads**: A read-only transaction selects a read timestamp
  `s_read = TT.now().latest` (or a historical timestamp for stale reads) and
  executes **lock-free** at any sufficiently up-to-date replica once
  `t_safe >= s_read`, avoiding read-write lock contention globally.
- **Operational Coupling**: Because commit-wait latency scales directly with
  `epsilon`, TrueTime relies on redundant GPS and atomic-clock time masters;
  if clock uncertainty spikes, write latency rises gracefully instead of
  corrupting consistency.

## 5. Primary References

- Corbett, J. C., et al. (2012) -- _Spanner: Google's Globally-Distributed Database_ (OSDI '12, USENIX):
  https://www.usenix.org/system/files/conference/osdi12/osdi12-final-16.pdf
- Corbett et al. OSDI '12 Presentation Slides (USENIX):
  https://files.usenix.org/s3fs-public/cdn/corbett_osdi12_slides.pptx
