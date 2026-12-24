# Research Supplement: Ben-Or (1983) -- Completely Asynchronous Randomized Agreement

- **Batch**: `21513-b542` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A721-A723`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Michael Ben-Or (1983), _Another Advantage of Free Choice: Completely Asynchronous Agreement Protocols (Extended Abstract)_, Proceedings of the Second Annual ACM Symposium on Principles of Distributed Computing (PODC '83), pp. 27--30: <https://cs.nyu.edu/~apanda/classes/sp25/papers/benor83.pdf>
  - On Consensus annotated summary of Ben-Or (1983): <https://onconsensus.com/papers/another-advantage-of-free-choice/>

## 1. Context: Circumventing FLP with Randomization

Fischer, Lynch, and Paterson (FLP, 1985; circulated earlier as an MIT technical report) proved that no **deterministic** asynchronous consensus protocol can tolerate even a single unannounced crash failure. Ben-Or (1983) delivered the first completely asynchronous **probabilistic** consensus protocols that guarantee agreement and **termination with probability 1** (almost-sure termination), even against a full-information adversary scheduler controlling message delivery order.

## 2. System Model and Correctness Criteria

- **Processes**: `N` asynchronous processes, each starting with a binary input `x_p in {0, 1}`, writing a final decision once to a write-once output register.
- **Asynchronous Message Buffer**: Messages `(P, m)` are delivered nondeterministically; the only liveness assumption is that every message sent to a process executing infinitely many `receive` steps is eventually delivered (no timing bounds).
- **Non-Triviality / Validity (C1)**: If all processes start with the same input `v`, the decision must be `v`.
- **Agreement**: No two correct processes decide on different values.
- **Probabilistic Termination**: Correct processes decide with probability 1 as rounds progress.

## 3. Core Theorems and Fault Thresholds

1. **Theorem 1 (Crash Faults, `t < N/2`)**: As long as a strict majority of processes remain operational (`N > 2t`), the two-phase asynchronous round protocol reaches agreement with probability 1.
2. **Theorem 2 (Byzantine Faults, `5t < N`)**: Extending the same two-phase voting-and-coin-flip structure to arbitrary Byzantine failures achieves completely asynchronous agreement whenever `5t < N` (later improved by Bracha to `3t < N` using reliable broadcast).
3. **Theorem 3 (Synchronous Speedup, `t = O(sqrt(N))`)**: When executed in a synchronous network with `t = O(sqrt(N))`, the expected number of rounds to reach agreement is **constant**, contrasting with the `t + 1` round lower bound for deterministic Byzantine agreement.

## 4. Two-Phase Round Mechanics (Crash-Fault Protocol)

Each asynchronous round `r` consists of two message-exchange phases where each process waits for `N - t` messages tagged with round `r`:

1. **Phase 1 (Proposal)**: Process `P` broadcasts `(1, r, x_p)`. Upon receiving `N - t` Phase-1 messages for round `r`, if more than `N / 2` carry the same value `v`, `P` proposes `(2, r, v)` in Phase 2; otherwise `P` proposes `(2, r, ?)` (undecided).
2. **Phase 2 (Decision or Coin Flip)**: Process `P` waits for `N - t` Phase-2 messages for round `r`:
   - If at least `t + 1` messages carry a concrete value `v` (not `?`), `P` adopts `v` for round `r + 1`; if more than `(N + t) / 2` (or in the `N > 2t` formulation, enough to guarantee every peer sees at least `t + 1`) carry `v`, `P` **decides** `v`.
   - If no value reaches the threshold, `P` flips an independent local fair coin (`0` or `1` with probability `1/2`) as its input for round `r + 1`.

## 5. Why Randomness Preserves Safety

Randomness is strictly quarantined to symmetry breaking when Phase 2 is inconclusive. Once any process gathers the quorum required to decide `v`, quorum intersection ensures every other process observes enough endorsements of `v` in Phase 2 to lock onto `v` in the next round rather than flipping a coin, preventing a lagging replica from overturning an established decision.
