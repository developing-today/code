# Research Supplement: Papadimitriou (1979) -- The Serializability of Concurrent Database Updates

- **Primary source**: Christos H. Papadimitriou, "The Serializability of Concurrent Database Updates", _Journal of the ACM (JACM)_, Vol. 26, No. 4, pp. 631-653, October 1979.
- **DOI**: `https://doi.org/10.1145/322154.322158`
- **Track / Batch**: Track A (`A676-A678`) / `21513-b509`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Problem Framing and Formal Model

Papadimitriou (1979) establishes the foundational complexity-theoretic framework for reasoning about correctness of interleaved transaction schedules in database systems. A transaction is modeled as a finite sequence of atomic read (`R_i(x)`) and write (`W_i(x)`) steps over a set of database entities, supplemented by two virtual boundary transactions: an initial transaction `T_0` that writes every entity before the schedule begins, and a final transaction `T_f` that reads every entity after the schedule ends.

A **history** (or schedule) `H` is an interleaving of the steps of transactions `T_1, ..., T_n` that preserves each transaction's internal step order. Because the scheduler does not interpret transaction semantics (uninterpreted functions), correctness must be defined syntactically in terms of equivalence to some serial execution of the same transactions.

## 2. Hierarchy of Serializability Classes

Papadimitriou defines and compares three nested equivalence notions:

1. **Final-State Serializability (FSR)**: Two histories are final-state equivalent if they produce the same Herbrand final database state for all interpretations of transaction functions. A history is in FSR if it is final-state equivalent to some serial history.
2. **View Serializability (VSR)**: Two histories are view equivalent if they have the same reads-from relation (every read observes the exact same write, including reads from `T_0`) and the same final writes (what `T_f` reads). Formally, `VSR` is a strict subset of `FSR` when dead transactions (whose writes are never read and overwritten before `T_f`) exist.
3. **Conflict Serializability (CSR / D2PL / DSR)**: Defined via pairs of conflicting operations on the same entity where at least one is a write (`R-W`, `W-R`, `W-W`). A history is in `CSR` if its directed conflict (serialization) graph `SG(H)` is acyclic. `CSR` is a strict subset of `VSR` because blind writes can make a history view-serializable even when its conflict graph contains a cycle.

## 3. Polygraphs and NP-Completeness of VSR

To characterize `VSR` and `FSR` combinatorially, Papadimitriou introduces **polygraphs** -- directed graphs augmented with choice pairs of arcs `(u -> v, w -> u)` representing the constraint that any overwriting transaction `w` must occur either before the writer `u` or after the reader `v` in a valid topological order.

- **Key theorem**: Testing whether a general history is in `VSR` (or `FSR`) is **NP-complete** (by reduction from 3-SAT / polygraph acyclicity).
- **Consequence for real schedulers**: No online database scheduler can accept all of `VSR` in polynomial time (assuming `P != NP`), which justifies why practical concurrency control protocols target tractable subsets such as `CSR` (checked in `O(V + E)` via cycle detection or enforced dynamically by Strict Two-Phase Locking, timestamp ordering, or serialization graph testing).

## 4. Two-Phase Locking (2PL) and Tractable Subsets

Papadimitriou further characterizes the set of schedules accepted by Two-Phase Locking (`2PL`) and shows that `2PL` is a strict subset of `CSR`: some conflict-serializable histories cannot be produced by any 2PL locking discipline without delaying or aborting transactions. Conversely, when transactions follow a two-step model (each transaction reads a set of entities, then writes a set of entities without blind writes, or under restricted read-before-write assumptions), `CSR` and `VSR` collapse or become polynomial-time recognizable.

## 5. Engineering Relevance for Distributed and Local Storage Engines

- **Protocol selection**: Modern transactional stores (MVCC + SSI, strict 2PL, OCC) intentionally trade theoretical schedule acceptance (`VSR \ CSR`) for polynomial-time conflict tracking and predictable abort semantics.
- **Blind-write edge cases**: Test suites validating serializability checkers (e.g., Elle / Jepsen or local cycle detectors) must distinguish `CSR` violations from `VSR` anomalies when blind writes are present.
- **Verification discipline**: Acyclicity of the precedence graph remains the canonical sufficient condition for serializability in deterministic and replicated state machines.
