# Research Supplement: Egalitarian Paxos (`EPaxos`) -- Leaderless 1-RTT Fast Path & Dependency Graphs

- **Batch**: `21513-b95` (`code-producer-seat`)
- **Track / Cells**: Track A (`A124`-`A126`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Egalitarian Paxos (`EPaxos`) from [There Is More Consensus in Egalitarian Parliaments -- Moraru, Andersen, & Kaminsky (SOSP 2013)](https://www.cs.cmu.edu/~dga/papers/epaxos-sosp2013.pdf) ([Abstract](https://www.cs.cmu.edu/~dga/papers/epaxos-sosp2013-abstract.html)). It explains how EPaxos removes the single-leader WAN bottleneck of Multi-Paxos/Raft, how non-interfering commands commit in 1 round trip via fast-path quorums while interfering commands fall back to a 2-round Paxos-Accept slow path, and how replicas agree on `(cmd, seq, deps)` tuples before execution.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Motivation: Eliminating the Single-Leader Bottleneck

In leader-based consensus (Multi-Paxos, Raft), every client write routes through one designated leader, imposing both a throughput ceiling (the leader's NIC/disk) and an extra wide-area RTT for clients located in non-leader regions. EPaxos makes all `N = 2F + 1` replicas equal (**egalitarian**): any replica `R` can act as the **command leader** for a client command in its own numbered instance sequence `R.1, R.2, ...`, achieving uniform load balancing and graceful degradation when replicas slow down or crash.

### 2.2 Phase 1 (PreAccept / Ordering Constraints) -- Fast Path vs Slow Path

When a command leader proposes a command `gamma` at instance `R.i`:

1. **Fast Path (1 RTT)**: The command leader computes initial ordering attributes `(seq, deps)` against interfering commands it has already seen and sends them to a fast-path quorum. Each replica updates `deps` and `seq` with any additional interfering commands it knows about and replies. If the command leader receives replies from a full **fast-path quorum** and **all updated `(seq, deps)` attributes agree**, it commits `(gamma, seq, deps)` immediately in **one round trip** (followed by asynchronous commit notifications).
2. **Slow Path (2 RTTs -- Phase 2 Paxos-Accept)**: If fewer than a fast-path quorum reply, or if replicas return **discordant** `(seq, deps)` attributes due to concurrent interfering commands (e.g., `C3` and `C4` touching the same key), the command leader waits for a simple majority (`floor(N/2) + 1 = F + 1`) of replies, takes the **union** of all reported `deps` and the **maximum** `seq`, and runs a classic Paxos-Accept second round across a simple majority before committing.

### 2.3 Safety & Execution Consistency

- **Instance & Attribute Safety**: For any instance `Q.i`, replicas commit at most one safe tuple `(gamma, seq_gamma, deps_gamma)`, ensuring every replica builds the same committed dependency graph before deterministically executing commands in dependency order.
- **Fault Tolerance**: Like classic Paxos, EPaxos tolerates `F` non-Byzantine crash failures with `N = 2F + 1` replicas (requiring only a simple majority of replicas to be non-faulty for liveness).

## 3. Architecture & Operational Guardrails

| Hazard                                              | Root Cause                                                                              | Guardrail                                                                                              |
| --------------------------------------------------- | --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| High conflict workload collapses to 2-RTT slow path | Concurrent writes to hot keys produce discordant `deps` replies across replicas         | Partition hot keys or evaluate leader-based Multi-Paxos/Flexible Paxos when write contention is high   |
| Tail-latency spikes during execution                | Long dependency chains/cycles delay execution until every transitive dependency commits | Define minimal, commutative interference predicates so unrelated operations never add dependency edges |
| Non-persistent log breaking stability on crash      | Instance `(cmd, seq, deps)` log kept only in memory                                     | Persist `cmds` log state durably before acknowledging Phase 1/Phase 2 replies                          |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [There Is More Consensus in Egalitarian Parliaments (SOSP 2013 PDF) -- CMU](https://www.cs.cmu.edu/~dga/papers/epaxos-sosp2013.pdf)
- [There Is More Consensus in Egalitarian Parliaments (Abstract) -- CMU](https://www.cs.cmu.edu/~dga/papers/epaxos-sosp2013-abstract.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | High conflict workload collapses to 2-RTT slow path | Concurrent writes to hot keys produce discordant `deps` replies across replicas | Partition hot keys or evaluate leader-based Multi-Paxos/Flexible Paxos when write contention is high |
  | Tail-latency spikes during execution | Long dependency chains/cycles delay execution until every transitive dependency commits | Define minimal, commutative interference predicates so unrelated operations never add dependency edges |
  | Non-persistent log breaking stability on crash | Instance `(cmd, seq, deps)` log kept only in memory | Persist `cmds` log state durably before acknowledging Phase 1/Phase 2 replies |
