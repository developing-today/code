# Research Supplement: Kubernetes -- API Priority and Fairness (`FlowSchema` & `PriorityLevelConfiguration`)

- **Batch**: `21513-b134` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F175`-`F177`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `kube-apiserver` request classification, concurrency isolation, seat borrowing, and fair queuing semantics from [Kubernetes API Reference: `PriorityLevelConfiguration` v1 (`flowcontrol.apiserver.k8s.io/v1`)](https://kubernetes.io/docs/reference/kubernetes-api/flowcontrol/priority-level-configuration-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `FlowSchema` Classification & `PriorityLevelConfiguration` Types

- **Unified Concurrency Pool**: When API Priority and Fairness (APF) is enabled on `kube-apiserver`, `--max-requests-inflight` (default 400) and `--max-mutating-requests-inflight` (default 200) are summed into a single concurrency pool partitioned across `PriorityLevelConfiguration` objects rather than coarsely gating read vs. write requests.
- **`FlowSchema` Routing**: Each incoming request matches the first `FlowSchema` (ordered by lowest `matchingPrecedence` first) whose `rules` apply, routes to its referenced `PriorityLevelConfiguration`, and is partitioned into flows by `distinguisherMethod` (`ByUser`, `ByNamespace`, or omitted for a single shared flow).
- **`Exempt` vs. `Limited` Levels**: `type: "Exempt"` bypasses queuing and concurrency limits without reducing capacity available to other levels (reserved for critical control-plane traffic). `type: "Limited"` allocates `nominalConcurrencyShares` (default 30; 0 creates a request "jail") and enforces `limitResponse` (`Reject` returning HTTP 429 immediately, or `Queue` with `queueLengthLimit` default 50 and `handSize` default 8).

### 2.2 Seat Borrowing (`lendablePercent` & `borrowingLimitPercent`)

- **Elastic Concurrency Sharing**: To avoid stranding idle seats while still isolating noisy neighbors, `LimitedPriorityLevelConfiguration` defines:
  - `lendablePercent` (0-100, default 0): fraction of `NominalCL` other levels may borrow, computed as `LendableCL(i) = round(NominalCL(i) * lendablePercent(i) / 100.0)`.
  - `borrowingLimitPercent` (optional): caps how many seats a level may borrow from peers; leaving it unset (`nil`) permits unbounded borrowing up to total available lent capacity.

## 3. Architecture & Operational Guardrails

| Hazard                                                                                  | Root Cause                                                                                                 | Guardrail                                                                                                                                                            |
| --------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Runaway controller or webhook flooding `kube-apiserver` and starving kubelet heartbeats | Routing custom workloads into `exempt` or leaving them unisolated in shared queues without a distinguisher | Keep `exempt` strictly for core control-plane traffic, classify custom workloads into dedicated `Limited` levels with `distinguisherMethod: ByUser` or `ByNamespace` |
| Unbounded seat borrowing starving peer priority levels under load spikes                | Leaving `borrowingLimitPercent` unset (`nil`) on bursty non-critical priority levels                       | Set explicit `borrowingLimitPercent` caps on non-critical levels and keep `lendablePercent` conservative on system-critical levels                                   |
| Nondeterministic `FlowSchema` matching                                                  | Assigning identical `matchingPrecedence` values to overlapping `FlowSchema` objects                        | Use unique `matchingPrecedence` integers for custom `FlowSchema` rules and audit built-in mandatory vs. suggested schemas before overrides                           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`PriorityLevelConfiguration` v1 (`flowcontrol.apiserver.k8s.io/v1`) -- Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/flowcontrol/priority-level-configuration-v1/)
