# Research Supplement: TreadMarks Distributed Shared Memory (1994)

- **Batch**: `21513-b358` (`code-producer-seat`)
- **Track / Cells**: Track A (`A475`-`A477`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: P. Keleher, A. L. Cox, S. Dwarkadas, and W. Zwaenepoel, _TreadMarks: Distributed Shared Memory on Standard Workstations and Operating Systems_, USENIX Winter 1994 -- https://www.usenix.org/conference/usenix-winter-1994-technical-conference/treadmarks-distributed-shared-memory-standard

## 1. Lazy Release Consistency (LRC) and Vector Timestamps (A475)

TreadMarks is a user-level software Distributed Shared Memory (DSM) system over commodity workstations and standard Unix virtual memory (`mprotect` + `SIGSEGV` handlers) that minimizes network traffic by replacing Sequential Consistency and Eager Release Consistency with **Lazy Release Consistency (LRC)**:

- **Lazy Propagation on Acquire (Not Release)**: Under Eager RC, a processor releasing a lock broadcasts all its modifications immediately to every node caching those pages. Under LRC, modifications are **deferred** until another processor performs a causally related `acquire` (lock acquire or barrier exit).
- **Interval Vector Timestamps**: Execution on each processor is divided into **intervals** separated by synchronization operations (`acquire`/`release`/`barrier`). Each interval is tagged with a vector timestamp; on `acquire`, the acquirer sends its current vector timestamp to the previous lock holder, which returns **write notices** only for intervals the acquirer has not yet observed.
- **Invalidation on Notice, Fetch on Demand**: Receiving a write notice merely marks the affected local page invalid (`PROT_NONE`); actual modification data is fetched lazily only if the acquiring processor later page-faults on that page.

## 2. Multiple-Writer Protocol and Twin/Diff Encoding (A476)

Because OS virtual memory pages (4 KB-8 KB) are far larger than typical application objects, single-writer page-based DSM suffers severely from **false sharing** (two processors writing distinct variables on the same page ping-pong the entire page across the network):

- **Copy-on-Write Twins**: When a processor first writes to a clean shared page, the `SIGSEGV` handler saves an unmodified copy (a **twin**) and upgrades the page to read-write (`PROT_READ | PROT_WRITE`).
- **Run-Length Diffs**: When another processor later needs that interval's modifications, TreadMarks compares the current page word-by-word against its twin to produce a compact **diff** encoding only the modified bytes.
- **Concurrent Multi-Writer Merging**: Two processors can concurrently write to disjoint offsets on the same page without false-sharing stalls; a third processor faulting on that page fetches and applies both diffs in causal order (tracked via interval timestamps).
- **Garbage Collection**: Because twins, diffs, and write notices accumulate over time, TreadMarks performs periodic synchronized garbage collection at barriers (reclaiming twins/diffs once all processors have incorporated them or re-synchronizing full page copies).

## 3. Spec-Gen Invariants and Test Targets (A477)

- **Data-Race-Free Requirement**: LRC guarantees Sequential Consistency semantics ONLY for properly synchronized (data-race-free) programs; unsynchronized concurrent writes to the same word on different nodes produce undefined merge behavior.
- **DSM & Consistency Test Targets**:
  1. Verify a processor executing `write(x); release(L)` does NOT send page diffs until a second processor executes `acquire(L)` and faults on `x`'s page.
  2. Verify two processors concurrently modifying disjoint offsets (`offset 0` and `offset 64`) on the same 4 KB page merge both diffs cleanly at a subsequent barrier with zero lost updates.
  3. Verify vector-timestamp diff filtering omits write notices for intervals already observed by the acquiring processor.
  4. Verify garbage collection reclaims obsolete twins and diffs without losing visibility of any unapplied causal interval.
- **Primary Source**: P. Keleher, A. L. Cox, S. Dwarkadas, and W. Zwaenepoel, *TreadMarks: Distributed Shared Memory on Standard Workstations and Operating Systems*, USENIX Winter 1994 -- https://www.usenix.org/conference/usenix-winter-1994-technical-conference/treadmarks-distributed-shared-memory-standard
