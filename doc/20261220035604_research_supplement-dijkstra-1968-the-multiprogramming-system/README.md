# Research Supplement: Dijkstra (1968) -- The Structure of the 'THE'-Multiprogramming System

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b425` / Track A / `A565-A567`
- Primary Publication Record: https://www.ndl.gov.in/re_document/acm_dl/1234567_acm_magaz/19730
- Reference Retrospective (Lampson): https://www.microsoft.com/en-us/research/wp-content/uploads/2023/03/Lampson-PCS-from-book.pdf

## Overview

Edsger W. Dijkstra's May 1968 paper in _Communications of the ACM_ (Vol. 11,
Issue 5) described the Technische Hogeschool Eindhoven ("THE")
multiprogramming operating system. Rather than building a monolithic kernel
with cyclic dependencies, Dijkstra structured the OS as a strict hierarchy of
abstraction levels where each layer relies exclusively on guarantees provided
by lower layers, enabling bottom-up verification and exhaustive testing of
each level before building the next.

## Layered Hierarchy and Semaphores

1. **Strict Downward Dependency Levels**:
   - Level 0 abstracts processor allocation, timer interrupts, and process
     scheduling so higher layers reason about independent sequential processes
     rather than raw CPU multiplexing.
   - Higher levels successively abstract virtual memory/paging, operator
     console communication, buffered I/O devices, and user programs.
   - Forbidding upward calls eliminates circular wait dependencies across
     abstraction boundaries and isolates faults to the level where they occur.
2. **Cooperating Sequential Processes and Semaphores**:
   - Synchronization between sequential processes is expressed through integer
     **semaphores** with two atomic primitives: `P(s)` (wait/decrement when
     `s > 0`, otherwise block) and `V(s)` (increment and wake a waiting
     process if any).
   - Semaphores cleanly separate mutual exclusion (critical sections) from
     producer-consumer condition synchronization.

## Spec-Gen Takeaways

- Enforce acyclic layer boundaries in crate and module architecture specs so
  lower layers can be verified and unit-tested without mocking or depending on
  higher layers.
- State per-layer preconditions, postconditions, and invariants explicitly so
  correctness proofs compose bottom-up across module boundaries.
