# Research Supplement: Tendermint / CometBFT BFT Consensus -- Polka, Locking & Instant Finality

- **Batch**: `21513-b101` (`code-producer-seat`)
- **Track / Cells**: Track A (`A133`-`A135`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Tendermint / CometBFT Byzantine fault-tolerant state-machine replication protocol -- its three-step round structure, polka locking invariant, and instant finality -- from [Buchman, Kwon & Milosevic (2018): The latest gossip on BFT consensus (arXiv:1807.04938)](https://arxiv.org/abs/1807.04938) and [SoK: Design Choices in Tendermint BFT Consensus](https://arxiv.org/html/2611.15847v1).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Round Structure: Propose, Prevote, Precommit

Tendermint reaches consensus height-by-height (`h`) across rounds (`r = 0, 1, ...`) under partial synchrony with fewer than `1/3` Byzantine voting power (`n >= 3f + 1`):

1. **Propose**: A deterministic round-robin proposer broadcasts a block proposal `v` (or re-proposes its `validValue` along with its `validRound` proof if it previously saw a polka).
2. **Prevote**: Validators validate the proposal and broadcast `prevote(h, r, id(v))`, or `prevote(h, r, nil)` if the proposal is missing, invalid, or conflicts with a locked block.
3. **Polka (`> 2/3` Prevotes)**: Observing prevotes for the same block `v` from more than `2/3` of total voting power constitutes a **polka** for `v` at round `r`.
4. **Precommit & Commit**: A validator observing a polka for `v` locks on `v` (`lockedValue = v`, `lockedRound = r`) and broadcasts `precommit(h, r, id(v))`. If the prevote timeout expires without a polka, it broadcasts `precommit(h, r, nil)`. Once a validator observes `> 2/3` precommits for `v` in the same round, it **commits `v` immediately** (instant single-block finality, zero probabilistic reorgs).

### 2.2 Locking Invariant & Liveness Without View-Change Subprotocol

- **Safety via Locking**: Once a correct validator precommits `v` in round `r`, it cannot prevote for any `v' != v` in a higher round unless it first observes a **polka for `v'`** at some round `vr > lockedRound`. By quorum intersection (`> 2/3` + `> 2/3` intersects in at least `> 1/3` voting power, containing at least one correct validator), no two conflicting blocks can both achieve `> 2/3` precommits in the same or different rounds unless `>= 1/3` of voting power equivocates.
- **Unified Round Progression**: Unlike PBFT's separate view-change protocol, Tendermint advances rounds uniformly via `timeoutPropose`, `timeoutPrevote`, and `timeoutPrecommit` (starting once `> 2/3` of any prevotes/precommits arrive) with linearly increasing round timeouts.

## 3. Architecture & Operational Guardrails

| Hazard                                         | Root Cause                                                                                     | Guardrail                                                                                                                          |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| Liveness stall after network partition heals   | Fixed short timeouts prevent a full propose-prevote-precommit round from completing within GST | Increase round timeouts monotonically with round number (`timeout_r = base + r * delta`)                                           |
| Safety violation (double-commit fork)          | `>= 1/3` of voting power double-signs conflicting prevotes/precommits (equivocation)           | Run evidence/slashing detectors to capture conflicting signed votes and hold equivocating validators cryptographically accountable |
| High validator count degrades gossip bandwidth | All-to-all prevote/precommit gossip scales quadratically (`O(n^2)`) per round                  | Bound active validator set size and separate consensus signing peers from public RPC sentry nodes                                  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [The latest gossip on BFT consensus -- Buchman, Kwon & Milosevic (arXiv:1807.04938)](https://arxiv.org/abs/1807.04938)
- [SoK: Design Choices in Tendermint BFT Consensus (arXiv)](https://arxiv.org/html/2611.15847v1)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Liveness stall after network partition heals | Fixed short timeouts prevent a full propose-prevote-precommit round from completing within GST | Increase round timeouts monotonically with round number (`timeout_r = base + r * delta`) |
  | Safety violation (double-commit fork) | `>= 1/3` of voting power double-signs conflicting prevotes/precommits (equivocation) | Run evidence/slashing detectors to capture conflicting signed votes and hold equivocating validators cryptographically accountable |
  | High validator count degrades gossip bandwidth | All-to-all prevote/precommit gossip scales quadratically (`O(n^2)`) per round | Bound active validator set size and separate consensus signing peers from public RPC sentry nodes |
