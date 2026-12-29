# Track A Supplement (A70-A72): Phi Accrual Failure Detector -- Adaptive Suspicion vs. Binary Timeouts

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems, Consensus, Coordination & Resilience) -- `A70`, `A71`, `A72`
- **Created**: 2026-12-12T08:16:00Z

## 1. Scope & Motivation

Fixed binary heartbeat timeouts force an uncomfortable trade-off in distributed
clusters: short timeouts trigger false-positive node evictions during GC pauses
or transient network jitter, while long timeouts delay failover after real
crashes. The Phi Accrual Failure Detector (Hayashibara et al., 2004; widely
deployed in Akka and Apache Cassandra) decouples monitoring from decision making
by outputting a continuous suspicion level `phi` dynamically calibrated to each
peer's recent heartbeat inter-arrival distribution.

## 2. Mathematical Model & Tuning Parameters (`A70`)

Given a sliding window of historical heartbeat inter-arrival times with
estimated mean and standard deviation, the suspicion level is:

`phi(t_now) = -log10(1 - F(t_now - t_last))`

where `F` is the cumulative distribution function of the normal distribution
fitted to recent inter-arrival samples.

| Parameter                                | Role                                            | Operational Trade-Off                                                                                            |
| ---------------------------------------- | ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| **`threshold`** (e.g., Akka default `8`) | Cutoff above which a peer is marked unreachable | Low threshold = faster crash detection, more false positives; high threshold = fewer mistakes, slower detection  |
| **`acceptable-heartbeat-pause`**         | Grace period added before `phi` climbs steeply  | Absorbs expected stop-the-world GC pauses or brief VM live-migration stalls                                      |
| **`min-std-deviation`**                  | Lower bound on estimated standard deviation     | Prevents `phi` from spiking instantaneously on hyper-regular LAN links when a single packet is delayed by 1-2 ms |
| **`max-sample-size`**                    | Sliding window length for inter-arrival history | Larger windows smooth out bursts; smaller windows adapt faster to regime shifts                                  |

Primary references:

- Akka Documentation -- Phi Accrual Failure Detector: https://doc.akka.io/libraries/akka-core/current/typed/failure-detector.html
- Akka.NET API Reference -- `PhiAccrualFailureDetector` Formula & Parameters: https://getakka.net/api/Akka.Remote.PhiAccrualFailureDetector.html

## 3. Practical Failure Modes & Multi-Action Suspicion (`A71`)

- **Asymmetric Partitions & Split-Brain**: An accrual failure detector only
  estimates unreachability from one observer's perspective; marking a peer
  unreachable MUST NOT by itself fence or re-elect leadership without quorum
  consensus or a split-brain resolver.
- **Graduated Actions**: Because `phi` is continuous, subsystems can react at
  different thresholds -- e.g., stop routing new traffic at `phi > 4`, trigger
  secondary probe/gossip verification at `phi > 6`, and declare down/rebalance
  state only at `phi > 8` to `12`.
- **Cold-Start Bias**: Before enough samples accumulate, seed the detector with
  `first-heartbeat-estimate` so newly joined peers are neither prematurely
  evicted nor ignored indefinitely.

## 4. Cluster Membership Guidelines for ID (`A72`)

1. **Prefer Continuous Suspicion (`phi`) Over Hard Static Timeouts for Peer
   Liveness**: Tune `acceptable-heartbeat-pause` and `min-std-deviation` for the
   deployment environment (LAN vs. cloud/WAN) rather than blindly raising raw
   heartbeat intervals.
2. **Use Graduated Responses Across Thresholds**: Shed load early on moderate
   suspicion, while gating destructive membership changes or shard handoffs on
   higher `phi` plus quorum confirmation.
3. **Never Treat Local Unreachability as Proof of Peer Crash**: Combine accrual
   detection with fencing tokens or consensus leases before reassigning stateful
   ownership.
   | Parameter | Role | Operational Trade-Off |
   | --- | --- | --- |
   | **`threshold`** (e.g., Akka default `8`) | Cutoff above which a peer is marked unreachable | Low threshold = faster crash detection, more false positives; high threshold = fewer mistakes, slower detection |
   | **`acceptable-heartbeat-pause`** | Grace period added before `phi` climbs steeply | Absorbs expected stop-the-world GC pauses or brief VM live-migration stalls |
   | **`min-std-deviation`** | Lower bound on estimated standard deviation | Prevents `phi` from spiking instantaneously on hyper-regular LAN links when a single packet is delayed by 1-2 ms |
   | **`max-sample-size`** | Sliding window length for inter-arrival history | Larger windows smooth out bursts; smaller windows adapt faster to regime shifts |
