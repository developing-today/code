# Research Supplement: Fidge (1988) -- Timestamps in Message-Passing Systems That Preserve the Partial Ordering

- **Track / Cells**: Track A (`A715-A717`)
- **Batch**: `21513-b538` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: Colin J. Fidge, "Timestamps in Message-Passing Systems That Preserve the Partial Ordering", _Proceedings of the 11th Australian Computer Science Conference (ACSC'88)_, February 1988, pp. 56-66 (`https://zoo.cs.yale.edu/classes/cs426/2012/lab/bib/fidge88timestamps.pdf`, `https://en.wikipedia.org/wiki/Vector_clock`)

## 1. Executive Summary

Colin Fidge (1988) independently introduced **vector timestamps** (also known as Fidge-Mattern vector clocks) specifically to support **post-mortem debugging and trace analysis** of asynchronous message-passing programs (such as CSP and Occam systems). Unlike Lamport's scalar logical clocks -- which collapse the causal partial order into an arbitrary total order and therefore cannot tell whether two traced events were causally related or genuinely concurrent -- Fidge's vector timestamping algorithm preserves the exact partial order of events while supporting both **synchronous (rendezvous)** and **asynchronous** message passing as well as **dynamic process creation and termination**.

## 2. Synchronous vs. Asynchronous Timestamp Rules

Each process `p_i` maintains a vector `c_i` indexed by process ID (initially zero for its own entry, and sparsely omitting unknown processes until learned via communication):

1. **Internal event at `p_i`**: Increment `c_i[i] := c_i[i] + 1`.
2. **Asynchronous send from `p_i` to `p_j`**:
   - `p_i` increments `c_i[i] := c_i[i] + 1` and attaches `c_i` to the message.
   - `p_j` increments `c_j[j] := c_j[j] + 1` and merges `c_j[k] := max(c_j[k], m[k])` for all `k != j`.
3. **Synchronous (CSP rendezvous) communication between `p_i` and `p_j`**:
   - Both processes increment their own entries (`c_i[i]`, `c_j[j]`), exchange vectors simultaneously, and each sets `c[k] := max(c_i[k], c_j[k])` for all `k`. Both sides of the rendezvous receive identical timestamps, reflecting atomic joint synchronization.
4. **Dynamic process fork/join**: When `p_i` spawns child `p_c`, `p_i` increments `c_i[i]` and passes a copy of `c_i` to initialize `c_c` (with `c_c[c] := 1`), allowing vector dimensions to grow dynamically as sparse maps rather than requiring a fixed static `N`.

## 3. Exact Causality Comparison and Debugging Invariants

For two events `e` (occurring on process `p_i` with timestamp `T_e`) and `f` (occurring on process `p_j` with timestamp `T_f`):

- **Causal precedence (`e -> f`)** holds if and only if `T_e[i] <= T_f[i]` (and `T_e[j] < T_f[j]` for strict precedence on distinct events).
- **Concurrency (`e || f`)** holds if and only if `T_e[i] > T_f[i]` and `T_f[j] > T_e[j]`.
- Because checking causality between two events with known originating process IDs inspects only two coordinates (`i` and `j`), trace analyzers can test causal race conditions in `O(1)` time per event pair once timestamps are logged.

## 4. Relevance to Distributed Tracing and Race Detection

- **Happens-before race detectors**: ThreadSanitizer-style data-race detectors and distributed trace causal analyzers build directly on Fidge's `O(1)` two-coordinate comparison (`T_e[i] <= T_f[i]`) and sparse dynamic process-creation model.
- **Complementary to Mattern (1989)**: Whereas Mattern emphasized global-state lattice theory and consistent cuts, Fidge's 1988 formulation introduced sparse/dynamic process spawning and synchronous rendezvous semantics directly applicable to actor and channel runtimes.

## 5. Verification Notes

- Docs-only research supplement (`compiled_by_producer: false`).
- Integrator verification: confirm Fidge (1988) source URLs resolve and timestamp rules match the original paper.
