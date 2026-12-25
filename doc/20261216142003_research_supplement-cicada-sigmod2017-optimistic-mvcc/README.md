# Cicada (SIGMOD 2017): Dependably Fast Multi-Core In-Memory Optimistic MVCC Transactions

- **Batch**: `21513-b254` (`Track A`, cells `A337`-`A339`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Motivation and Core Design Thesis

Hyeontaek Lim, Michael Kaminsky, and David G. Andersen introduced **Cicada** at ACM SIGMOD 2017 to solve a recurring weakness in multi-core in-memory OLTP engines: protocols tuned for low-contention workloads (such as Silo or TicToc) can suffer severe throughput collapse under high contention, while heavyweight multi-version concurrency control (MVCC) engines incur steep memory-allocation and version-chain traversal costs under low contention. Cicada demonstrates that a single **optimistic MVCC** architecture can achieve both low-contention efficiency comparable to single-version designs and high-contention stability.

## 2. Architectural Building Blocks

| Mechanism                                   | Design Principle                                                                                                                                                  | Problem Solved                                                                                             |
| ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| **Optimistic MVCC**                         | Transactions read consistent versions at a chosen timestamp without acquiring read locks, buffer writes locally, and validate/install new versions at commit time | Eliminates shared-memory read-lock cache-line ping-pong while supporting non-blocking read-only snapshots. |
| **Loosely Synchronized Distributed Clocks** | Each worker thread maintains a local monotonic timestamp clock loosely synchronized with other threads rather than incrementing a single global atomic counter    | Removes the central timestamp-allocation bottleneck on high-core-count servers.                            |
| **Best-Effort Inlining**                    | Embeds the most recent version directly inside the record header slot whenever feasible, falling back to out-of-line version chains only when needed              | Matches single-version cache locality for hot records and eliminates pointer chasing on the common path.   |
| **Rapid Garbage Collection**                | Reclaims superseded versions aggressively using lightweight per-thread epoch/watermark tracking                                                                   | Prevents version-chain bloat and allocator pressure during update-heavy workloads.                         |
| **Contention Regulation**                   | Globally coordinated adaptive backoff delays retrying transactions after aborts                                                                                   | Prevents livelock and abort storms that cause throughput collapse in traditional optimistic protocols.     |

## 3. Execution and Validation Flow

1. **Read Phase**: The transaction selects a commit timestamp from its thread-local loosely synchronized clock and reads visible versions from shared memory (benefiting from best-effort inlining) while buffering updates in a private write set.
2. **Pre-Validation and Write Installation**: Before full validation, Cicada orders write-set entries deterministically and installs pending versions (or detects early write-write conflicts) to abort doomed transactions cheaply before wasting cache coherence traffic.
3. **Validation Phase**: Verifies that no concurrent transaction with an earlier timestamp overwrote any record in the read set (preserving serializability) and updates read-timestamp metadata selectively to minimize unnecessary cache-line dirtying.
4. **Commit or Backoff**: On success, pending versions become visible; on abort, pending versions are rolled back and contention regulation adjusts the retry backoff window.

## 4. Trade-Offs and Applicability

- **Long-Running Transactions vs. GC**: As noted in subsequent MVCC analyses, even aggressive garbage collection can be pinned when a single long-running read transaction holds back the global minimum active timestamp, lengthening version chains for concurrently updated hot tuples.
- **Systems Relevance**: Cicada's combination of **inlined latest versions**, **early abort detection**, and **adaptive contention regulation** directly informs modern high-core-count transactional engines and lock-free metadata stores where workload skew fluctuates dynamically.

## 5. Primary References

- Hyeontaek Lim, Michael Kaminsky, and David G. Andersen, _Cicada: Dependably Fast Multi-Core In-Memory Transactions_, ACM SIGMOD 2017: https://faculty.cc.gatech.edu/~jarulraj/courses/4420-s19/papers/06-mvcc2/lim-sigmod2017.pdf
- CMU Computer Science Publications record (Lim, Kaminsky, Andersen, SIGMOD 2017): https://www.csd.cmu.edu/publications-by-person/15949?page=1
