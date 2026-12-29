# Research Supplement: Liskov (1988) -- Distributed Programming in Argus

- **Batch**: `21513-b401` (Track A, cells `A532-A534`)
- **Primary Sources**:
  - B. Liskov, "Distributed Programming in Argus," Communications of the ACM, Vol. 31, No. 3, pp. 300-312, March 1988 (DBLP record): <https://dblp.org/pid/l/BarbaraLiskov>
  - Related implementation paper: B. Liskov, D. Curtis, P. Johnson, and R. Scheifler, "Implementation of Argus," SOSP 1987 (Semantic Scholar): <https://www.semanticscholar.org/paper/Implementation-of-Argus-Liskov-Curtis/1b0db89288bdddddf00cb7b11105830d7c8641b0>

## 1. Guardians and Fault-Tolerant Distributed Modules

Developed at MIT LCS as a successor to CLU, Argus provides linguistic support for building distributed programs that remain consistent across node crashes and network partitions. Its two core abstractions are **guardians** and **atomic actions**:

- **Guardians**: Dynamically created, resilient computational modules (analogous to monitors across network nodes) that encapsulate state and expose handler calls to remote callers.
- **System Goals**: Argus targets localized failure domains, dynamic reconfiguration while running, node autonomy, explicit data placement, concurrency, and invariant-preserving consistency.

## 2. Atomic Actions and Atomic Abstract Data Types

- **Indivisibility and Recoverability**: Argus actions execute atomically -- either committing so all modified objects transition to their new state, or aborting so all effects vanish as if the action never ran.
- **Atomic Objects**: Shared state accessed by concurrent actions is encapsulated in atomic abstract data types that enforce read/write locking with versioning (writes execute against a copy of the current version and replace the old version only upon commit).

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the cited reference URLs resolve.
