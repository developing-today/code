# Research Supplement: Munin -- Software DSM with Release Consistency (1991)

- **Batch**: `21513-b367` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A487`-`A489`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: J. B. Carter, J. K. Bennett, and W. Zwaenepoel, _Implementation and Performance of Munin_, Proceedings of the 13th ACM SOSP, Operating Systems Review 25(5):152-164 (October 1991) -- https://dblp.org/rec/conf/sosp/CarterBZ91

## 1. Software Release Consistency and Twin/Diff Write-Shared Protocol (A487)

Munin addresses the false-sharing and messaging overhead of page-based sequential-consistency DSM systems (such as Ivy) by introducing software **eager release consistency** and **multiple-writer protocols**:

- **Release Consistency (RC)**: Shared memory modifications are buffered locally until the writing processor executes a synchronization `release` (unlock or barrier), at which point all pending updates are propagated before the release completes.
- **Delayed Update Queue (DUQ)**: Munin records modified pages in a per-node DUQ during a critical section, batching and merging multiple writes to the same page into a single network transmission at `release` time.
- **Twin and Diff Generation (Write-Shared Pages)**: To allow multiple processors to write concurrently to disjoint fields on the same VM page without ping-ponging ownership, Munin traps the first write fault, copies the clean page into a **twin**, and at `release` computes a word-by-word **diff** against the twin, shipping only the modified words to peers holding copies.

## 2. Type-Specific Coherence Protocols (A488)

Rather than forcing one coherence mechanism on every shared variable, Munin lets programmers annotate shared data objects with access-pattern classes:

1. **Read-Only**: Replicated on demand; writes trigger a runtime error.
2. **Migratory**: Accessed exclusively by one thread at a time (e.g., inside a mutex); migrates ownership and data together in a single message while invalidating the previous copy.
3. **Write-Shared**: Concurrently written by multiple threads to distinct regions of a page; uses twin/diff propagation under release consistency.
4. **Conventional (Single-Writer / Multiple-Reader)**: Falls back to standard write-invalidate when no specialized pattern applies.

## 3. Spec-Gen Invariants and Test Targets (A489)

- **Release Consistency & Twin/Diff Test Targets**:
  1. Verify two concurrent writers modifying disjoint byte ranges on the same write-shared page produce non-overlapping diffs that merge losslessly at barrier release without false-sharing page thrashing.
  2. Verify writes buffered in the DUQ are flushed and acknowledged before a lock `release` becomes visible to the next `acquire` holder.
  3. Verify a migratory object transfers both data and exclusive ownership in one round-trip and invalidates the prior holder's local mapping.
  4. Verify a write fault to a `Read-Only` annotated page traps deterministically without mutating peer replicas.
- **Primary Source**: J. B. Carter, J. K. Bennett, and W. Zwaenepoel, *Implementation and Performance of Munin*, Proceedings of the 13th ACM SOSP, Operating Systems Review 25(5):152-164 (October 1991) -- https://dblp.org/rec/conf/sosp/CarterBZ91
