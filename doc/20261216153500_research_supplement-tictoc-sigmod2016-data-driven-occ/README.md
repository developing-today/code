# TicToc (SIGMOD 2016): Time Traveling Optimistic Concurrency Control

- **Batch**: `21513-b257` (`Track A`, cells `A340`-`A342`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Motivation and Key Innovation

Xiangyao Yu, Andrew Pavlo, Daniel Sanchez, and Srinivas Devadas presented **TicToc** (_Time Traveling Optimistic Concurrency Control_) at ACM SIGMOD 2016 to eliminate two major bottlenecks in many-core in-memory OLTP engines:

1. **Centralized Timestamp Allocation**: Traditional timestamp-ordering (T/O) protocols assign each transaction a monotonically increasing timestamp from a global counter or synchronized clock, creating severe coherence contention at high core counts.
2. **False Aborts in Classic OCC**: Protocols such as Silo and Hekaton validate a transaction's read set by checking whether any read tuple was overwritten before commit; if another transaction modified tuple `x` after transaction `A` read `x`, `A` aborts even when a valid serializable ordering (`A` before `B`) exists.

TicToc replaces centralized timestamp allocation with **decentralized, data-driven timestamp management**: each tuple stores its own write timestamp (`wts`) and read timestamp (`rts`), and a committing transaction dynamically computes a valid logical commit timestamp directly from the timestamps of the tuples it touched.

## 2. Tuple Metadata and Validation Protocol

| Component                        | Mechanism                                                                                                                                                                                     | Benefit                                                                                                         |
| -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| **64-bit `TS_word`**             | Packs a lock bit, `wts`, and `rts` (encoded as a delta relative to `wts`) into a single 64-bit atomic word per tuple (adopting Silo's compact word layout)                                    | Allows atomic reads and CAS updates without extra cache misses.                                                 |
| **Ordered Write-Set Locking**    | At commit time, locks all tuples in the transaction's write set in primary-key order                                                                                                          | Prevents concurrent writes to the same rows while guaranteeing deadlock freedom across committing transactions. |
| **Commit Timestamp Calculation** | Computes `commit_ts` from read-set `wts` values and write-set `rts + 1` values so `commit_ts` falls within the validity interval `[wts, rts]` of every read tuple                             | Allows a transaction to logically serialize _before_ a concurrent writer ("time traveling") without aborting.   |
| **Selective `rts` Extension**    | If a read tuple's current `rts < commit_ts`, attempts to extend its `rts` to `commit_ts` (only aborting if the tuple was overwritten with a newer `wts` or is locked by a conflicting writer) | Avoids unnecessary aborts when read tuples were modified at a later timestamp (`wts_new > commit_ts`).          |

### Concrete Time-Travel Example (Paper Figure 1)

1. Transaction `A` reads tuple `x` (`wts = 2`, `rts = 3`) and records `(x, wts=2, rts=3)` in its read set.
2. Transaction `B` writes tuple `x` and commits at timestamp `4` (setting `x`'s new `wts = 4`, `rts = 4`).
3. Transaction `A` writes tuple `y` (whose previous `rts = 2`). TicToc computes `A`'s `commit_ts = 3`. Because `commit_ts = 3` already lies within the `[2, 3]` validity window of the version of `x` that `A` read, `A` commits at logical timestamp `3` -- logically before `B` (`4`) -- without even re-reading `x`. Classic OCC (Silo/Hekaton) would have aborted `A`.

## 3. Empirical Results and Limitations

- **Reported Gains**: Across many-core OLTP benchmarks in the SIGMOD 2016 evaluation, TicToc achieved up to **92% higher throughput** while reducing the **abort rate by 3.3x** relative to prior algorithms.
- **Logical vs. Physical Commit Order**: Because a transaction's logical `commit_ts` can precede physical commit time, systems requiring strict linearizability (external consistency) must account for the decoupling between logical and physical order.
- **Phantom Protection**: The SIGMOD 2016 paper notes that extending data-driven timestamp management to order-preserving indexes for full phantom prevention under serializability was left for future work.

## 4. Primary References

- Xiangyao Yu, Andrew Pavlo, Daniel Sanchez, and Srinivas Devadas, _TicToc: Time Traveling Optimistic Concurrency Control_, ACM SIGMOD 2016 (DOI `10.1145/2882903.2882935`): https://db.cs.cmu.edu/papers/2016/yu-sigmod2016.pdf
- DSpace@MIT archival record: https://dspace.mit.edu/entities/publication/e06283d7-512b-4e8f-adfe-5120cc753510
