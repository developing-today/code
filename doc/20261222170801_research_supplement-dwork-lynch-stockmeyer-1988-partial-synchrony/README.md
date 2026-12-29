# Research Supplement: Dwork, Lynch, and Stockmeyer (1988) -- Consensus in the Presence of Partial Synchrony

- **Programme**: `developing-today/code #20785` / `#21513` (`Refs #18437`)
- **Track / Items**: Track A (`A724-A726`)
- **Batch**: `21513-b545` (`code-producer-seat`)
- **Primary Sources**:
  - Cynthia Dwork, Nancy A. Lynch, Larry J. Stockmeyer (1988), _Consensus in the Presence of Partial Synchrony_, Journal of the ACM (JACM) 35(2): 288-323: https://groups.csail.mit.edu/tds/papers/Lynch/jacm88.pdf
  - Harvard SEAS publication record: https://dwork.seas.harvard.edu/publications/consensus-presence-partial-synchrony

## 1. Problem Framing and Partial Synchrony Models (A724)

Synchronous consensus protocols rely on known, fixed upper bounds on message delivery delay (`Delta`) and processor step time (`Phi`), whereas purely asynchronous consensus is impossible in the presence of even a single unannounced crash fault (FLP). Dwork, Lynch, and Stockmeyer (DLS 1988) bridge this gap by introducing **partial synchrony** in two dual formulations:

1. **Unknown Fixed Bound**: Upper bounds `Delta` (message delay) and `Phi` (relative processor speed) exist and hold from the start of execution, but their values are unknown to the processors a priori.
2. **Eventual Bound via Global Stabilization Time (GST)**: Bounds `Delta` and `Phi` are known to processors, but they are guaranteed to hold only after an unknown **Global Stabilization Time** (`GST`, written `T`), i.e., over the interval `[T, infinity)`. Before `GST`, messages may be arbitrarily delayed and clocks may drift without bound.

In both models, protocols must preserve **Safety** (agreement and validity) across the entire execution -- including arbitrary asynchronous periods prior to `GST` -- while guaranteeing **Liveness** (termination) once the system enters the synchronous regime after `GST`.

## 2. Fault Models and Exact Resiliency Bounds (A725)

DLS 1988 establishes tight maximum-resiliency bounds across four canonical fault classes for a system of `N` processors with at most `t` faulty processors:

| Fault Class                 | Adversary Capability                                       | Necessary and Sufficient Resiliency |
| --------------------------- | ---------------------------------------------------------- | ----------------------------------- |
| Crash (Fail-Stop)           | Faulty processors halt cleanly without corrupting messages | `N >= 2t + 1` (`N > 2t`)            |
| Omission                    | Faulty processors may drop outgoing or incoming messages   | `N >= 2t + 1` (`N > 2t`)            |
| Byzantine (Authenticated)   | Arbitrary behavior with unforgeable digital signatures     | `N >= 3t + 1` (`N > 3t`)            |
| Byzantine (Unauthenticated) | Arbitrary behavior without cryptographic signatures        | `N >= 3t + 1` (`N > 3t`)            |

Key boundary properties:

- **Safety Under Partition**: If `N <= 2t` (crash/omission) or `N <= 3t` (Byzantine), a pre-GST network partition or equivocating coalition can force two disjoint subsets of correct processors to decide conflicting values, violating agreement even if the network later stabilizes.
- **Validity / Strong Unanimity**: Protocols maintain a `PROPER` set of candidate values so that if all correct processors begin with the same initial value `v`, only `v` can ever be decided.

## 3. Basic Round Model, Phase Locking, and Clock Synchronization (A726)

DLS 1988 structures protocol execution into a **basic round model** composed of three sequential subrounds per round -- **Send**, **Receive**, and **Computation** -- organized into multi-round **phases**, each coordinated by a rotating designated processor (coordinator).

### Value-Locking Invariant (Lemma 3.1)

To maintain agreement across asynchronous periods while allowing progress after `GST`, processors attach phase numbers to **locks** on candidate values:

1. **Single-Value Lock Per Phase**: No two distinct values `v != v'` can become locked by correct processors in the same phase `k` (enforced by quorum intersection: `N - t` votes under `N >= 3t + 1` or `N >= 2t + 1` depending on the fault model).
2. **Decision Persistence**: If any correct processor decides value `v` in the smallest decision phase `k`, then at least `t + 1` correct processors hold a lock on `v` at phase `k` and retain a lock on `v` at phase `>= k` throughout all subsequent phases.
3. **Lock Release Discipline**: A processor releases a lock on `v` from phase `p` only upon observing proof that another value `v'` acquired a lock at a strictly higher phase `p' > p`. Because at least `t + 1` correct processors keep `v` locked once decided, no conflicting value can gather sufficient acceptable votes to form a higher-phase lock.

### Fault-Tolerant Distributed Clock Synchronization

To simulate synchronized rounds when processors only have local physical clocks with bounded drift after `GST`, DLS 1988 pairs the consensus core with a fault-tolerant clock synchronization layer. Processors exchange round-advancement messages and advance logical clocks once a quorum threshold signals readiness, ensuring that after `GST` all correct processors overlap in the same logical phase long enough for a correct coordinator to drive unanimous locking and decision.

## 4. Engineering Takeaways for Distributed Systems Specs

- **Separate Safety Quorums from Liveness Timeouts**: Safety invariants must depend solely on quorum intersection (`N >= 2t + 1` for crash, `N >= 3t + 1` for Byzantine) and monotonic phase/view numbers, never on wall-clock timeouts.
- **Monotonic Lock-Release Proofs**: Any view-change or leader-election spec (e.g., PBFT, HotStuff, Tendermint) should explicitly prove the DLS Lemma 3.1 invariant that a locked/committed value remains represented in every future quorum intersection.
- **Post-GST Convergence Testing**: Deterministic simulation harnesses should inject unbounded pre-GST message reordering and partitions, then restore bounded `Delta` at `GST` to verify bounded-round termination without safety regressions.
