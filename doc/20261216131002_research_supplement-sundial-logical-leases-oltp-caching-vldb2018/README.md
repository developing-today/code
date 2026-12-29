# Sundial: Harmonizing Concurrency Control & Caching in Distributed OLTP (PVLDB 2018)

- **Batch**: `21513-b252` (`Track A`, cells `A334`-`A336`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - Xiangyao Yu, Yu Xia, Andrew Pavlo, Daniel Sanchez, Larry Rudolph, Srinivas Devadas, "Sundial: Harmonizing Concurrency Control and Caching in a Distributed OLTP Database Management System", PVLDB 11(10): 1289-1302, 2018: https://db.cs.cmu.edu/papers/2018/p1289-yu.pdf
  - MIT DSpace Archive Entry: https://dspace.mit.edu/entities/publication/23e134f1-89b8-4e35-a00c-32cf10eadfe7

## 1. Core Bottlenecks in Distributed OLTP

Distributed in-memory OLTP transactions face two coupled penalties:

1. **Remote network latency**: Accessing tuples on remote partitions elongates transaction execution time relative to single-partition transactions.
2. **Contention amplification**: Longer execution windows widen the conflict window, driving up lock wait times (under 2PL) or spurious abort rates (under classic OCC).

Sundial addresses both bottlenecks with a single mechanism -- **logical leases** -- that simultaneously reduces read-write aborts via dynamic transaction reordering and maintains cache coherence for locally cached remote tuples.

## 2. Logical Leases & Dynamic Commit-Timestamp Ordering

Every tuple carries a logical lease `[wts, rts]` (write timestamp and read timestamp) representing the discrete logical time interval during which that tuple version is valid:

- **Dynamic commit timestamp (`commit_ts`)**: Instead of fixing a transaction's serialization order at start time, Sundial computes `commit_ts` dynamically during the prepare phase so that it falls within the overlapping lease intervals of all accessed tuples.
- **Example**: If transaction `T1` reads tuple `A` with lease `[0, 1]` and tuple `B` with lease `[1, 2]`, and writes tuple `D` (creating lease `[1, 1]`), `T1` can commit at logical timestamp `1` because `1` overlaps every accessed lease -- even if `T2` concurrently writes `A` at `[2, 2]`.
- **Lease extension**: When a read tuple's `rts` is smaller than the transaction's tentative `commit_ts`, Sundial attempts to extend `rts` on the owning partition (succeeding whenever no conflicting write occurred), avoiding unnecessary OCC aborts without blocking concurrent readers.

## 3. Hybrid Conflict Handling & Three-Phase Execution

Sundial separates conflict classes rather than forcing one concurrency-control policy across both:

| Conflict Type   | Sundial Mechanism                                                   | Rationale                                                                             |
| --------------- | ------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| **Write-Write** | Pessimistic 2PL with **Wait-Die** deadlock prevention               | Prevents wasted work and cascading aborts on hot write keys.                          |
| **Read-Write**  | Optimistic validation with **logical leases** & dynamic `commit_ts` | Keeps reads non-blocking while dynamically reordering transactions to cut OCC aborts. |

Each distributed transaction progresses through three phases: **(1) Execution** (acquiring write locks via Wait-Die, reading tuples and their `[wts, rts]` leases), **(2) Prepare** (computing `commit_ts` and validating/extending read leases), and **(3) Commit** (updating written tuples with new leases and releasing locks).

## 4. Unified Cache Coherence & Evaluation Highlights

- **Caching via the same leases**: Remote tuples can be cached in a server's local main memory along with their `[wts, rts]` leases. A transaction reading a locally cached tuple validates it identically during prepare (via lease overlap or renewal) without requiring a separate directory-based invalidation protocol, while supporting dynamic working sets and concurrent reads.
- **Measured gains**: In PVLDB 2018 benchmarks, Sundial achieved up to **57% higher throughput** and **41% lower latency** than the next-best distributed concurrency control protocol under high contention, and its lease-based caching boosted throughput by up to **4.6x** on skewed read-intensive workloads.
