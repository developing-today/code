# Research Supplement: Naiad (SOSP 2013) -- Timely Dataflow, Pointstamps & Progress Tracking

- **Batch**: `21513-b169` (`code-producer-seat`)
- **Track / Cells**: Track A (`A223`-`A225`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Naiad: A Timely Dataflow System (Murray, McSherry, Isaacs, Isard, Barham, Abadi; SOSP '13, pp. 439-455, DOI 10.1145/2517349.2522738)](https://sigops.org/s/conferences/sosp/2013/papers/p439-murray.pdf) alongside formal verification context from [Verified Progress Tracking for Timely Dataflow (ITP 2021)](https://drops.dagstuhl.de/storage/00lipics/lipics-vol193-itp2021/LIPIcs.ITP.2021.10/LIPIcs.ITP.2021.10.pdf). It covers the timely dataflow computational model, structured nested loop timestamps, the low-level vertex notification API, and distributed pointstamp progress tracking.

## 2. Timely Dataflow Graph & Structured Loop Timestamps (`A223`)

- **Structured nested loop contexts**: A timely dataflow computation is a directed graph of stateful vertices organized into possibly nested loop contexts. Three system-provided structural vertices transform logical timestamps as messages cross loop boundaries:
  - **Ingress**: Appends a new loop counter initialized to `0` upon entering a loop.
  - **Feedback**: Increments the innermost loop counter along cyclic back-edges.
  - **Egress**: Strips the innermost loop counter upon exiting a loop.
- **Logical timestamps**: Each message carries a structured timestamp `(epoch, <c_1, ..., c_k>)`, combining an external input epoch with one loop counter per enclosing loop context. This allows streaming ingestion, batch aggregation, and iterative/nested graph algorithms to execute concurrently inside a single dataflow graph without global barriers.

## 3. Vertex Programming API & Notification Guarantee (`A224`)

- **Four-method vertex contract**: Every vertex implements two callbacks -- `OnRecv(e, m, t)` (handle message `m` arriving on edge `e` at timestamp `t`) and `OnNotify(t)` (act once timestamp `t` is complete) -- and invokes two system calls -- `SendBy(e, m, t)` (emit message) and `NotifyAt(t)` (request future completion notification).
- **Completion guarantee**: The runtime guarantees that `v.OnNotify(t)` is invoked only after no further `v.OnRecv(e, m, t')` with `t' <= t` can ever be delivered to vertex `v`. Operators can therefore buffer partial state per timestamp and flush or finalize exact results deterministically.

## 4. Pointstamps, Path Summaries & Distributed Frontiers (`A225`)

- **Pointstamps & `could-result-in` relation**: A **pointstamp** `(t, l)` pairs a logical timestamp `t` with a graph location `l` (vertex or edge). Using precomputed graph **path summaries** `Psi[l1, l2]`, the runtime tests whether an event at `(t1, l1)` could transitively produce an event at `(t2, l2)` by checking `Psi[l1, l2](t1) <= t2`.
- **Occurrence counts, precursor counts & antichains**: Each worker tracks an _occurrence count_ (outstanding messages and pending notifications at a pointstamp) and a _precursor count_ (active preceding pointstamps in `could-result-in` order). A notification becomes deliverable when its precursor count drops to zero. Across workers, distributed progress tracking exchanges pointstamp count deltas to maintain conservative timestamp frontiers (antichains). The original Naiad runtime was implemented in C# (~22,700 LOC).

## 5. Actionable Engineering Takeaways

1. **Use structured multi-dimensional timestamps instead of global barriers for iterative streaming**: Keeping epoch and loop counters distinct lets multiple epochs and iterations overlap in flight while preserving deterministic finality.
2. **Precompute static path summaries on graph construction**: Turns dynamic reachability checks during progress tracking into fast algebraic comparisons `Psi[l1, l2](t1) <= t2`.
3. **Separate data plane from progress-tracking deltas**: Coalescing pointstamp occurrence updates amortizes coordination overhead across high-throughput data batches.

## 6. References

- [Naiad: A Timely Dataflow System (SOSP 2013 PDF)](https://sigops.org/s/conferences/sosp/2013/papers/p439-murray.pdf)
- [Verified Progress Tracking for Timely Dataflow (ITP 2021 PDF)](https://drops.dagstuhl.de/storage/00lipics/lipics-vol193-itp2021/LIPIcs.ITP.2021.10/LIPIcs.ITP.2021.10.pdf)
- **Occurrence counts, precursor counts & antichains**: Each worker tracks an *occurrence count* (outstanding messages and pending notifications at a pointstamp) and a *precursor count* (active preceding pointstamps in `could-result-in` order). A notification becomes deliverable when its precursor count drops to zero. Across workers, distributed progress tracking exchanges pointstamp count deltas to maintain conservative timestamp frontiers (antichains). The original Naiad runtime was implemented in C# (~22,700 LOC).
