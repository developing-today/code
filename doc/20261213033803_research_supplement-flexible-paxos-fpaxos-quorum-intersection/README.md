# Research Supplement: Flexible Paxos (`FPaxos`) -- Cross-Phase Quorum Intersection

- **Batch**: `21513-b92` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A121`-`A123`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Flexible Paxos: Quorum Intersection Revisited -- Howard, Malkhi, & Spiegelman (2016)](https://arxiv.org/pdf/1608.06696) (also archived at [Flexible Paxos -- DNB](https://d-nb.info/1365635422/34)). It explains why classic Paxos majority quorums are strictly stronger than safety requires, how `FPaxos` splits Phase 1 (`Q1`) and Phase 2 (`Q2`) quorums so only cross-phase quorums intersect, and the resulting latency and availability trade-offs for Multi-Paxos deployments.

## 2. Primary Specification & Grounded Mechanics

### 2.1 The Core Insight: Cross-Phase Intersection Only

Classic Paxos requires every pair of quorums to intersect, typically enforced via majorities of size `floor(N/2) + 1`. Flexible Paxos observes that Paxos's safety proof **never** relies on two Phase 1 (`Prepare`) quorums intersecting each other or two Phase 2 (`Propose`/`Accept`) quorums intersecting each other -- it only requires that **every Phase 1 quorum `Q1` intersects every Phase 2 quorum `Q2`**:

- **Formal Quorum Invariant**: Given acceptors `A`, valid Phase 1 quorum set `Q1_set`, and valid Phase 2 quorum set `Q2_set`, safety holds iff `for all Q1 in Q1_set, for all Q2 in Q2_set: Q1 intersect Q2 != empty`.
- **Simple Cardinality Quorums**: For uniform-size quorums over `N` acceptors, `|Q1| + |Q2| > N` is sufficient.
- **Even-Sized Cluster Win**: With `N = 4` acceptors, classic Paxos requires majorities of `3` for both phases. `FPaxos` allows `|Q2| = 2` and `|Q1| = 3`, reducing steady-state replication quorum size by one without sacrificing safety.

### 2.2 Asymmetric Steady-State vs Failover Optimization

In Multi-Paxos, Phase 1 runs rarely (only during leader election/failover), whereas Phase 2 runs on **every** committed log entry:

- **Shrinking `Q2`, Growing `Q1`**: Choosing a smaller `|Q2|` (e.g., `|Q2| = 2`, `|Q1| = N - 1`) cuts steady-state replication traffic and tail commit latency because the leader waits for fewer acceptors per write.
- **Grid Quorums**: Arranging `N = r * c` acceptors in a grid lets Phase 2 use any single row (size `c`) and Phase 1 use one acceptor from every row (size `r`), shrinking **both** `Q1` and `Q2` below `floor(N/2) + 1` while guaranteeing cross-phase intersection.

### 2.3 Failure-Tolerance Trade-Off

Shrinking `|Q2|` narrows the failure budget for **leader election**:

- `FPaxos` guarantees full progress (both phases) for up to `|Q2| - 1` acceptor failures (because `|Q1| = N - |Q2| + 1` acceptors must remain reachable to form `Q1`).
- If between `|Q2|` and `N - |Q2|` acceptors fail while the current leader stays healthy, steady-state Phase 2 replication can still continue using the remaining `Q2` quorum, **but** if the leader fails, a new leader cannot be elected until enough acceptors recover to form `Q1`.

## 3. Architecture & Operational Guardrails

| Hazard                                           | Root Cause                                                              | Guardrail                                                                                                   |
| ------------------------------------------------ | ----------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| Leader failover stalls during maintenance window | Small `                                                                 | Q2                                                                                                          | `implies large`         | Q1               | = N - | Q2  | + 1`; losing ` | Q2                                                           | ` nodes blocks Phase 1 | Budget rolling restarts strictly below ` | Q2  | ` simultaneous unavailable acceptors |
| Misconfigured dynamic quorum changes             | Changing `Q1`/`Q2` without ensuring new `Q1` intersects all prior `Q2`s | Treat quorum reconfiguration as a replicated state transition ensuring intersection with prior `Q2` quorums |
| Applying `FPaxos` blindly to unstable WAN links  | Frequent leader elections make large `                                  | Q1                                                                                                          | ` a liveness bottleneck | Use asymmetric ` | Q2    | <   | Q1             | ` only when leaders are stable and Phase 2 dominates traffic |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Flexible Paxos: Quorum Intersection Revisited -- Howard, Malkhi, & Spiegelman (arXiv)](https://arxiv.org/pdf/1608.06696)
- [Flexible Paxos: Quorum Intersection Revisited -- DNB Archive](https://d-nb.info/1365635422/34)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Leader failover stalls during maintenance window | Small `|Q2|` implies large `|Q1| = N - |Q2| + 1`; losing `|Q2|` nodes blocks Phase 1 | Budget rolling restarts strictly below `|Q2|` simultaneous unavailable acceptors |
  | Misconfigured dynamic quorum changes | Changing `Q1`/`Q2` without ensuring new `Q1` intersects all prior `Q2`s | Treat quorum reconfiguration as a replicated state transition ensuring intersection with prior `Q2` quorums |
  | Applying `FPaxos` blindly to unstable WAN links | Frequent leader elections make large `|Q1|` a liveness bottleneck | Use asymmetric `|Q2| < |Q1|` only when leaders are stable and Phase 2 dominates traffic |
