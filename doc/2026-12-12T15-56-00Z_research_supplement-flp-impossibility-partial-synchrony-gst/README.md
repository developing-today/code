# Track A Supplement (A88-A90): FLP Impossibility & Partial Synchrony (GST) Boundaries

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems, Consensus & Fault Tolerance) -- `A88`, `A89`, `A90`
- **Created**: 2026-12-12T15:56:00Z

## 1. Scope & Motivation

Every production consensus protocol (Raft, Paxos, PBFT, HotStuff) is shaped by
a foundational negative result: the **FLP Impossibility Theorem** (Fischer,
Lynch, and Paterson, 1985). FLP proves that in a purely asynchronous network
with no upper bound on message delivery or process scheduling delay, **no
deterministic consensus algorithm** can guarantee all three properties
(Agreement, Validity, and Termination) if even **one** process can suffer a
crash fault. Understanding how real systems circumvent FLP clarifies why
consensus protocols separate **safety** from **liveness** and why timeout
tuning cannot eliminate split-brain risks on its own.

## 2. The FLP Theorem & Core Intuition (`A88`)

| Consensus Property         | Definition                                       | Status Under Pure Asynchrony + 1 Crash                                                   |
| -------------------------- | ------------------------------------------------ | ---------------------------------------------------------------------------------------- |
| **Agreement (Safety)**     | No two correct processes decide different values | Preserved by Raft/Paxos/PBFT even during arbitrary network delays                        |
| **Validity (Safety)**      | Any decided value was proposed by some process   | Preserved regardless of timing                                                           |
| **Termination (Liveness)** | Every correct process eventually decides         | Cannot be guaranteed deterministically alongside Agreement + Validity in pure asynchrony |

Core intuition:

- In an asynchronous system, a process `p` waiting for a message from `q`
  cannot distinguish between "`q` has crashed" and "`q` (or the network) is
  merely slow."
- If `p` waits forever, liveness fails when `q` actually crashed; if `p`
  proceeds without `q`, an adversary can delay messages just long enough to
  keep the system poised in a bivalent state indefinitely.

## 3. Circumventing FLP: Partial Synchrony (DLS 1988) vs. Randomization (`A89`)

To build solvable consensus, protocols relax either the **timing model** or
**determinism**:

1. **Partial Synchrony & Global Stabilization Time (Dwork, Lynch & Stockmayer, 1988)**:
   - The network may behave completely asynchronously for an arbitrary prefix of
     an execution, until an unknown **Global Stabilization Time (GST)**, after
     which a known upper bound `Delta` on message delivery delay (and relative
     process speed bound) holds.
   - **Indulgent / Safety-Always Protocols**: Paxos, Raft, PBFT, and HotStuff
     preserve **Safety (Agreement + Validity)** at _all_ times (even before GST
     under total asynchrony) and guarantee **Liveness (Termination)** once the
     network stabilizes past GST.
2. **Randomized Asynchronous Protocols (Ben-Or 1983 & Common Coins)**:
   - Replace deterministic termination with probabilistic termination
     (terminating with probability 1) using local randomness or a threshold
     cryptographic common coin (e.g., HoneyBadgerBFT / VRF-based protocols),
     avoiding timeout assumptions altogether at the cost of extra rounds or
     threshold-crypto setup.

## 4. Engineering Takeaways for Production Systems (`A90`)

- **Never Couple Safety to Timeouts**: Leader leases or clock-based shortcuts
  that assume bounded clock drift/GC pauses trade away asynchrony-safe
  Agreement; if a pause exceeds the lease, two leaders can commit conflicting
  writes.
- **Expect Liveness Stalls During Asynchrony**: When packet loss, asymmetric
  partitions, or GC pauses exceed election timeouts, Raft/Paxos/PBFT are
  _designed_ to stall rather than violate safety. Design clients with bounded
  retries, circuit breakers, and explicit degraded-read policies.
- **Randomized Election Timeouts**: Raft's randomized election timeouts do not
  violate FLP; they break split-vote symmetry probabilistically once the
  network reaches a stable window (post-GST).

## 5. Primary References

- Lecture Notes on Distributed Consensus (FLP 1985 & DLS 1988 Partial Synchrony / GST):
  https://tropars.github.io/downloads/lectures/DS/DS-5-consensus.pdf
- Half a Century of Distributed Byzantine Fault-Tolerant Consensus (arXiv 2407.19863v3):
  https://arxiv.org/html/2407.19863v3
  | Consensus Property | Definition | Status Under Pure Asynchrony + 1 Crash |
  | --- | --- | --- |
  | **Agreement (Safety)** | No two correct processes decide different values | Preserved by Raft/Paxos/PBFT even during arbitrary network delays |
  | **Validity (Safety)** | Any decided value was proposed by some process | Preserved regardless of timing |
  | **Termination (Liveness)** | Every correct process eventually decides | Cannot be guaranteed deterministically alongside Agreement + Validity in pure asynchrony |
  preserve **Safety (Agreement + Validity)** at _all_ times (even before GST
  _designed_ to stall rather than violate safety. Design clients with bounded
