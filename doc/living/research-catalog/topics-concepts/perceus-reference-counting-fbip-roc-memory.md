# Perceus Reference Counting, Functional-But-In-Place (FBIP) Reuse & Roc's Memory Model

- **Slug**: `perceus-reference-counting-fbip-roc-memory`
- **Category**: `topics-concepts`
- **Lane**: `lane-3` (`languages-apps-runtimes`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [Koka Language — Algebraic Effects & Perceus Reuse](../software-tools/koka-language-algebraic-effects-perceus.md)
  - [Roc Programming Language & Platform Architecture](../software-tools/roc.md)
  - [Latency Ladder & Tail Latency](../crosscutting/latency-ladder.md)

## 1. Executive Summary

Purely functional languages traditionally paid a steep tail-latency tax from tracing garbage collectors (stop-the-world pauses, high heap headroom, unpredictable cache eviction). **Perceus** (Reinking, Xie, de Moura & Leijen, PLDI 2021; implemented in **Koka** and closely related to Lean 4's and **Roc's** opportunistic in-place mutation) flips this trade-off by combining **exact, compiler-inserted reference counting**, **borrowed-parameter inference**, **drop specialization**, and **Functional-But-In-Place (FBIP / FIP)** reuse analysis ([FP²: Fully in-Place Functional Programming, Microsoft Research](https://www.microsoft.com/en-us/research/wp-content/uploads/2023/05/fbip.pdf)).

When an immutable value's runtime reference count equals `1` (`is-unique`), the compiler reuses its memory cell in place without calling `free`/`malloc`—yielding C/Rust-class allocation rates while preserving pure value semantics. For `developing-today/code`, understanding Perceus and FBIP explains why **Roc** can power locked-60 Hz **ROC Arcade** games and predictable **Launchpad** edge handlers without tracing GC pauses—and where accidental sharing silently degrades in-place reuse into O(N) copies.

## 2. Core Mechanics of Perceus & FBIP

Per the Microsoft Research formalization ([FP² PDF](https://www.microsoft.com/en-us/research/wp-content/uploads/2023/05/fbip.pdf)):

1. **Exact Reference Counting & Immediate Reclamation**: Unlike deferred RC or tracing GC, Perceus inserts `dup` (increment) and `drop` (decrement) precisely at the last use of each binding. Objects are reclaimed immediately when `RC(x) == 0`, minimizing peak resident memory (RSS) and keeping hot objects in L1/L2 cache.
2. **Borrowing Annotations**: Read-only parameters are marked borrowed so callers do not increment/decrement reference counts across function boundaries.
3. **Reuse Tokens & Dynamic `is-unique` Dispatch**: When pattern-matching a constructor and immediately allocating a constructor of the same size/tag family, Perceus emits a `drop-reuse` token:
   - **Fast path (`RC == 1`)**: Reuse the input cell address (`&xs`) in place, writing updated fields directly with zero allocator traffic.
   - **Slow path (`RC > 1`)**: Decrement the parent, increment retained children, and allocate fresh memory so shared persistent references stay immutable.
4. **Drop Specialization**: When freeing a unique cell whose fields are immediately reassigned, Perceus skips unnecessary `dup`/`drop` pairs on unchanged child pointers.
5. **Static `fip(n)` / `fbip(n)` Guarantees**: The 2023 FP² extension introduces static `fip(n)` annotations (allocating at most constant `n` constructors, e.g., `fip(1)` for splay-tree insertion) embedded directly into the dynamic Perceus linear resource calculus (`λ_fip`), ensuring functions execute with zero dynamic allocation when passed unique inputs.

## 3. Memory Management Trade-Offs (Perceus/Roc vs. Rust vs. Tracing GC)

| Dimension                        | Perceus / Roc Opportunistic RC                               | Rust Ownership + Borrow Checker             | Tracing GC (JVM / Go / V8)                  |
| -------------------------------- | ------------------------------------------------------------ | ------------------------------------------- | ------------------------------------------- |
| **Tail Latency (p99/p999)**      | Predictable (no STW pauses; bounded drop cascades)           | Deterministic (RAII, zero RC overhead)      | Pause/barrier jitter under high allocation  |
| **In-Place Mutation Ergonomics** | Pure value syntax; automatic when `RC == 1`                  | Explicit `&mut` / lifetimes                 | Requires mutable structs or escape analysis |
| **Cyclic References**            | Cannot collect cycles (must be acyclic by design, as in Roc) | Needs `Weak` / arenas                       | Collected automatically                     |
| **Multithreaded Sharing**        | Atomic RC overhead unless thread-local / copy-on-send        | Zero-cost `Send`/`Sync` compile-time checks | Concurrent mark/sweep write barriers        |
| **Silent Perf Cliff**            | Holding an extra reference silently disables in-place reuse  | Compile error on aliasing `&mut`            | Allocation rate spikes trigger GC cycles    |

## 4. Failure Modes & Performance Pitfalls

1. **Silent De-Optimization via Accidental Sharing**: If a Roc or Koka game loop retains a debug snapshot or closure capturing the previous `Model` state, `RC` becomes `2` and every `List.set` / record update silently falls back from `O(1)` in-place mutation to `O(N)` full-buffer copying—causing sudden frame-time spikes.
2. **Cascading Drop Latency**: Dropping the last reference to a deep tree or large list recursively frees all children synchronously on the hot thread, causing a micro-pause unless freed incrementally or via arena/slab hosts.
3. **Cycle Impossibility / Leak Risk**: As noted in exact-RC analyses ([hd-lang Perceus issue](https://github.com/HerringtonDarkholme/hd-lang/issues/2848)), `RC(x) == 0` implies unreachability, but unreachability does not imply `RC(x) == 0` in languages permitting cyclic graphs. Roc avoids cycles by disallowing mutable reference cells in pure code; graph workloads (`id-graph-v1`) must use index/handle-based arenas rather than pointer cycles.

## 5. Cross-Platform, Wasm & Android Implications

- **Tiny Wasm Footprints**: Because Perceus/Roc needs no tracing GC runtime, compiled `wasm32` modules avoid both GC binary bloat and Wasm-GC browser version gates, running predictably in `workerd` isolates and mobile WebViews.
- **Host Allocator Pairing**: On native Linux/Android hosts, pairing Roc's Perceus-style RC with a thread-caching allocator (`mimalloc` or host-managed slab) minimizes the cost of the `RC > 1` fallback path.

## 6. Concrete Relevance to `developing-today/code`

- **ROC Arcade Hot-Loop Discipline**: Never retain live references to previous-frame `Model` values inside the active simulation tick; serialize compact input logs (`id-run-v1`) or copy only explicit keyframe snapshots so Roc's uniqueness optimization keeps frame updates zero-allocation.
- **Allocation Regression Audits**: Add allocation-count assertions in Roc host test harnesses for core tick functions (analogous to Koka's `fip(0)` check) so accidental sharing regressions fail CI immediately.

## 7. Primary Citations

- Anton Lorenzen, Daan Leijen, Wouter Swierstra (Microsoft Research, May 2023), [FP²: Fully in-Place Functional Programming (Building on Perceus PLDI 2021)](https://www.microsoft.com/en-us/research/wp-content/uploads/2023/05/fbip.pdf)
- GitHub (`HerringtonDarkholme/hd-lang`, Dec 2026), [Investigate Perceus Reuse Analysis, Drop Specialization & Exact RC Invariants](https://github.com/HerringtonDarkholme/hd-lang/issues/2848)
- Simon Dima (Oct 2025), [Compiling Lean Programs — Perceus Reference Counting Background](https://www.normalesup.org/~sdima/2025_extraction_report.pdf)
