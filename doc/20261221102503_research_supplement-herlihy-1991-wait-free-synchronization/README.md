# Research Supplement: Maurice Herlihy (1991) -- _Wait-Free Synchronization_

- **Track / Slice**: Track A (A646-A648)
- **Batch**: `21513-b486` (`code-producer-seat`)
- **Base Commit**: `f1977ef7309efbfa260c06e9e9e374df3dbc81aa`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Maurice Herlihy, _Wait-Free Synchronization_, ACM Transactions on Programming Languages and Systems (TOPLAS), Vol. 13, No. 1, pp. 124-149, January 1991, DOI `10.1145/114005.102808` ([Semantic Scholar](https://www.semanticscholar.org/paper/Wait-free-synchronization-Herlihy/d907dfd33609905981a34e217f29a48fee3f7145); [ResearchGate PDF](https://www.researchgate.net/publication/2648040_Wait-Free_Synchronization))

## 1. Wait-Free Progress and Fault Tolerance

A **wait-free** implementation of a concurrent data object guarantees that **every process** completes any operation in a **finite number of its own steps**, regardless of the execution speeds, scheduling delays, page faults, or undetected halting failures of all other processes.

Unlike lock-based synchronization (which suffers from deadlock, priority inversion, and convoying when a lock holder is preempted or crashes), wait-freedom makes no fairness or liveness assumptions about other threads.

## 2. Consensus Numbers and the Synchronization Hierarchy

Herlihy introduces a reduction technique to answer the fundamental question: _"Given two concurrent objects `X` and `Y`, does there exist a wait-free implementation of `X` from `Y`?"_

1. **Consensus protocol requirements**: A wait-free consensus protocol must satisfy:
   - **Consistency (Agreement)**: distinct processes never decide on distinct values.
   - **Wait-freedom**: every process decides after a finite number of steps.
   - **Validity**: the common decision value is the input of some process.
2. **Consensus number**: Each concurrent object type has an associated **consensus number** -- the maximum number of processes `n` for which wait-free consensus can be solved using any number of instances of that object together with atomic read/write registers.
3. **Impossibility across levels**: In a system of `n` or more concurrent processes, it is **impossible** to construct a wait-free implementation of an object with consensus number `n` using only objects whose consensus numbers are strictly less than `n`.
4. **Atomic read/write registers at the bottom (level 1)**: Herlihy proves that atomic read/write registers have consensus number **1** -- they cannot solve wait-free consensus even for 2 processes, and therefore cannot provide wait-free implementations of stronger shared data structures (such as queues, stacks, or read-modify-write primitives) without hardware support.

## 3. Universality Theorem

In the second half of the paper, Herlihy proves that **universal objects** exist:

- Any object type capable of solving `n`-process consensus is **universal** for a system of `n` processes -- meaning it can be used (together with atomic registers) to construct a wait-free, linearizable implementation of **any** sequential object type for up to `n` processes.
- Hardware primitives with consensus number **`infinity`** (such as Compare-And-Swap / `CAS` or Load-Linked/Store-Conditional / `LL/SC`) are universal for an arbitrary number of processes, explaining why modern CPU instruction sets and language memory models (such as Rust `std::sync::atomic::Atomic*::compare_exchange`) center on `CAS`/`LL-SC` rather than plain loads and stores.

## 4. Engineering Takeaways

- **Choose primitives by consensus power**: Lock-free and wait-free concurrent structures in multi-threaded systems fundamentally require universal primitives (`compare_exchange`) whenever multiple writers must linearize state transitions without mutual exclusion.
- **Separate safety (linearizability) from progress (lock-free vs. wait-free)**: Even with universal primitives, practical algorithms often use lock-free `CAS` loops (system-wide progress) and reserve full wait-free helping schemes (per-thread bounded progress) for latency-critical or real-time paths.
