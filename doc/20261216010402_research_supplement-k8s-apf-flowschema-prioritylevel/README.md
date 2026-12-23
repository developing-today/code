# Research Supplement: Kubernetes API Priority and Fairness (FlowSchema & PriorityLevelConfiguration)

- **Batch**: `21513-b231` | **Track**: `F` (`F304`-`F306`)
- **Primary Sources**:
  - [Kubernetes Docs: API Priority and Fairness](https://kubernetes.io/docs/concepts/cluster-administration/flow-control/)
  - [Kubernetes API Reference: PriorityLevelConfiguration v1](https://kubernetes.io/docs/reference/kubernetes-api/flowcontrol/priority-level-configuration-v1/)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. F304 -- Classification Pipeline (`FlowSchema`)

API Priority and Fairness (APF, API group `flowcontrol.apiserver.k8s.io/v1`) replaces the coarse `--max-requests-inflight` / `--max-mutating-requests-inflight` global limits on `kube-apiserver` with fine-grained request classification and fair queuing.

- **Precedence Ordering**: Each `FlowSchema` specifies `matchingPrecedence` in `1..10000` (lower integer = higher precedence; ties broken lexicographically by name). Every incoming request is matched against `FlowSchema` rules in ascending precedence order, and the **first match wins**.
- **Distinguisher Method**: A matched `FlowSchema` extracts a flow distinguisher (`ByUser` or `ByNamespace`, or omitted to collapse all matching requests into one shared flow) and forwards the request to its referenced `PriorityLevelConfiguration`.
- **Built-In Safety Net**: System schemas such as `exempt`, `probes`, `system-leader-election`, and the catch-all `catch-all` (`matchingPrecedence: 10000`) ensure control-plane liveness and fallback classification even if custom schemas are misconfigured.

## 2. F305 -- Concurrency Allocation and Shuffle-Sharding (`PriorityLevelConfiguration`)

- **Level Types**:
  - `Exempt`: Requests bypass queuing and never consume concurrency seats (reserved for critical cluster-admin or system health traffic; optional `nominalConcurrencyShares` and `lendablePercent` allow lending unused seats).
  - `Limited`: Allocates seats proportionally via `nominalConcurrencyShares` (NCS) across the server's total concurrency limit (`--max-requests-inflight + --max-mutating-requests-inflight`). `lendablePercent` (`0..100`) and `borrowingLimitPercent` govern dynamic seat borrowing across idle and busy priority levels.
- **Limit Response (`Queue` vs. `Reject`)**: When all seats for a `Limited` level are occupied, `limitResponse.type: Reject` immediately returns HTTP `429 Too Many Requests`, whereas `Queue` places the request into a shuffle-sharded queue set.
- **Shuffle-Sharding Parameters (`QueuingConfiguration`)**: Defaults are `queues: 64`, `queueLengthLimit: 50`, and `handSize: 8`. A hash of the flow distinguisher selects `handSize` queues out of `queues`, and the request enters the shortest queue in that hand, isolating noisy tenants from well-behaved flows with high probability. Setting `queues: 1` disables shuffle-sharding.

## 3. F306 -- Seat Accounting, Observability, and Spec-Gen Contracts

- **Multi-Seat Requests**: Unlike simple HTTP counters, APF accounts for request weight: large `LIST` requests can occupy more than 1 concurrency seat based on estimated object count, and `WATCH` requests consume 1 seat (or list-equivalent seats for streaming lists) during initial burst delivery and `0` seats once steady-state watching begins.
- **Response Headers and Prometheus Metrics**: `kube-apiserver` annotates responses with `X-Kubernetes-PF-FlowSchema-UID` and `X-Kubernetes-PF-PriorityLevel-UID` headers and exposes `apiserver_flowcontrol_request_wait_duration_seconds`, `apiserver_flowcontrol_dispatched_requests_total`, `apiserver_flowcontrol_rejected_requests_total`, and `apiserver_flowcontrol_current_inqueue_requests`.
- **Spec-Gen Invariants**: Any formal model of APF admission control MUST verify: (1) deterministic first-match classification under `matchingPrecedence` + lexicographic tie-break, (2) `handSize <= queues` validation on `QueuingConfiguration`, (3) bounded queue wait and `429` shedding when all `handSize` queues reach `queueLengthLimit`, and (4) seat-conservation accounting across `lendablePercent` borrowing cycles.
