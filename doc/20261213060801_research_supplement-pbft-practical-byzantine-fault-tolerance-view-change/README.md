# Research Supplement: Practical Byzantine Fault Tolerance (`PBFT`) -- `3f + 1` Replicas, Three-Phase Commit & View Change

- **Batch**: `21513-b97` (`code-producer-seat`)
- **Track / Cells**: Track A (`A127`-`A129`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Practical Byzantine Fault Tolerance (`PBFT`) from [Practical Byzantine Fault Tolerance -- Miguel Castro & Barbara Liskov (OSDI 1999, MIT CSAIL)](https://css.csail.mit.edu/6.824/2014/papers/castro-practicalbft.pdf) and the [ISTIC Byzantine Fault Tolerance Lecture Notes](https://istic.univ-rennes.fr/sites/istic.univ-rennes.fr/files/medias/files/elabbadi-istic-2023_10-4_byzantine_2_0.pdf). PBFT is the foundational state-machine replication protocol capable of tolerating arbitrary (Byzantine/malicious) replica faults in asynchronous networks like the Internet.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Fault Model & the `3f + 1` Bound

- **Byzantine Faults**: Faulty nodes may crash, drop or delay messages, corrupt local state, or send conflicting (equivocating) messages to different peers.
- **Minimum Replica Count (`N = 3f + 1`)**: Tolerating up to `f` simultaneous Byzantine faults in an asynchronous network requires at least `3f + 1` replicas (fewer than `1/3` faulty). Because `f` replicas might not reply, a quorum can be at most `N - f = 2f + 1`; any two quorums of size `2f + 1` intersect in at least `f + 1` replicas, guaranteeing at least one honest (non-faulty) replica in every quorum intersection.
- **Safety vs Liveness Separation**: PBFT guarantees **safety** (linearizable total order across honest replicas) even under full asynchrony, while requiring weak synchrony (bounded message delay growth) only for **liveness**.

### 2.2 Normal-Case Three-Phase Agreement & View Changes

Replicas move through numbered **views** where one replica serves as the **primary** (`p = v mod N`) and the remaining replicas act as **backups**:

1. **Pre-Prepare**: The primary assigns a sequence number `n` to a client request and multicasts `<PRE-PREPARE, v, n, d>` to backups.
2. **Prepare**: Each honest backup validates the message and multicasts `<PREPARE, v, n, d, i>`. Collecting `2f` matching prepares from distinct backups (plus the pre-prepare) forms a **prepared certificate**, proving honest replicas agree on `(v, n, d)` within view `v`.
3. **Commit**: Replicas multicast `<COMMIT, v, n, d, i>`. Collecting `2f + 1` matching commits establishes a **committed-local** invariant ensuring the order survives across subsequent **view changes** triggered if backups suspect a faulty primary.
4. **Checkpointing & Proactive Recovery**: Periodic stable checkpoints allow log garbage collection and bound replay windows; proactive recovery allows tolerating more than `f` total faults over the system's lifetime as long as fewer than `1/3` fail within a vulnerability window.

## 3. Architecture & Operational Guardrails

| Hazard                                     | Root Cause                                                                            | Guardrail                                                                                                                          |
| ------------------------------------------ | ------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| Quadratic `O(N^2)` message amplification   | All-to-all `PREPARE` and `COMMIT` broadcasts scale poorly with large validator sets   | Keep PBFT committee sizes compact or evaluate threshold-signature / linear-view-change BFT variants (e.g., HotStuff) for large `N` |
| Safety breakdown under correlated failures | `> f` replicas share identical OS/software vulnerabilities and fail within one window | Diversify replica implementations/deployments and combine with proactive recovery and signed checkpoints                           |
| Client replay or equivocation              | Faulty client sends inconsistent requests or reuses timestamps                        | Authenticate client requests and enforce monotonic per-client request timestamps with reply caching                                |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Practical Byzantine Fault Tolerance (OSDI 1999 PDF) -- Castro & Liskov, MIT CSAIL](https://css.csail.mit.edu/6.824/2014/papers/castro-practicalbft.pdf)
- [Practical Byzantine Fault Tolerance -- ISTIC / Univ. Rennes Lecture Slides](https://istic.univ-rennes.fr/sites/istic.univ-rennes.fr/files/medias/files/elabbadi-istic-2023_10-4_byzantine_2_0.pdf)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Quadratic `O(N^2)` message amplification | All-to-all `PREPARE` and `COMMIT` broadcasts scale poorly with large validator sets | Keep PBFT committee sizes compact or evaluate threshold-signature / linear-view-change BFT variants (e.g., HotStuff) for large `N` |
  | Safety breakdown under correlated failures | `> f` replicas share identical OS/software vulnerabilities and fail within one window | Diversify replica implementations/deployments and combine with proactive recovery and signed checkpoints |
  | Client replay or equivocation | Faulty client sends inconsistent requests or reuses timestamps | Authenticate client requests and enforce monotonic per-client request timestamps with reply caching |
