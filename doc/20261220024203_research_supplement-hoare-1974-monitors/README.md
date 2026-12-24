# Research Supplement: Hoare (1974) -- Monitors: An Operating System Structuring Concept

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b423` / Track A / `A562-A564`
- Primary Publication Record: https://www.cs.ox.ac.uk/people/publications/type/Tony.Hoare.html
- Reference Commentary (OSTEP): https://pages.cs.wisc.edu/~remzi/OSTEP/threads-monitors.pdf

## Overview

C. A. R. Hoare's October 1974 paper in _Communications of the ACM_ (Vol. 17,
No. 10, pp. 549-557), building on Per Brinch Hansen's concurrent structuring
work, formalized the **monitor** as a language-level abstraction that bundles
shared state, an initialization statement, and mutually exclusive procedures
into a single module. At most one process executes inside a monitor at any
instant, encapsulating synchronization invariants alongside the protected data.

## Core Mechanics and Hoare vs. Mesa Semantics

1. **Mutual Exclusion by Construction**:
   - Calling a monitor procedure implicitly acquires the monitor's mutual
     exclusion lock and releases it upon return or wait.
2. **Condition Variables (`wait` and `signal`)**:
   - Processes unable to proceed call `c.wait()`, atomically releasing the
     monitor lock and suspending on condition queue `c`.
   - Another process restoring the predicate calls `c.signal()` to resume a
     waiting process.
3. **Hoare vs. Mesa Signaling Semantics**:
   - Under **Hoare semantics**, `signal()` transfers monitor ownership
     immediately to the awakened waiter so the waited-for predicate is
     guaranteed to hold when `wait()` returns (allowing `if` checks).
   - Under **Mesa semantics** (Lampson & Redell, adopted by POSIX pthreads,
     Java, and Rust `Condvar`), `signal()` is only a hint: the woken thread
     must re-acquire the lock later, so callers MUST re-check the predicate in
     a `while` loop to guard against intervening threads and spurious wakeups.

## Spec-Gen Takeaways

- Always specify `while (!predicate) condvar.wait(...)` loops (Mesa semantics)
  in concurrency specifications and codegen templates so invariants hold across
  preemptive schedulers and spurious wakeups.
- Pair every shared-state invariant with an explicit condition variable and
  broadcast vs. single-signal wake policy to prevent missed wakeups (e.g.,
  producer waking another producer on a shared queue).
