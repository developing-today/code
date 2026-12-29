# Track A Supplement (A73-A75): Hedged Requests, Tied Requests & Bounded Tail-Latency Budgets (The Tail at Scale)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems, Consensus, Replication & Fault Tolerance) -- `A73`, `A74`, `A75`
- **Created**: 2026-12-12T10:00:00Z

## 1. Scope & Motivation

In fan-out distributed services, rare single-node latency hiccups (GC pauses,
background compaction, queuing bursts, noisy neighbors) amplify sharply: if a
request fans out to 100 leaf replicas and each replica has a 1% chance of a
slow response, roughly 63% of overall requests hit the tail. Dean and Barroso's
"The Tail at Scale" establishes practical, low-overhead redundancy patterns for
taming tail latency without over-provisioning the entire fleet.

## 2. Tail-Tolerance Patterns (`A73`)

| Pattern              | Mechanism                                                                                                                                                                          | Cost & Primary Benefit                                                                      |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| **Hedged Requests**  | Wait a short delay (typically the 95th-percentile latency) before issuing a duplicate read to a second replica; use whichever finishes first and cancel the other                  | Cuts 99.9th-percentile latency dramatically with only ~5% extra load when deferred to p95   |
| **Tied Requests**    | Enqueue the request on two replicas simultaneously, tagging each with the peer's identity so whichever starts execution first immediately sends a cancellation to the peer's queue | Reduces queuing delay without waiting for a p95 timer, while capping wasted execution work  |
| **Canary Requests**  | Probe 1-2 leaf servers before fanning out a new or untrusted query to all shards                                                                                                   | Prevents a deterministic crash-inducing query from taking down every replica simultaneously |
| **Micro-Partitions** | Assign many small partitions per physical machine rather than a 1:1 shard-to-host mapping                                                                                          | Smooths load imbalance and speeds recovery across remaining healthy nodes                   |

Primary references:

- Jeffrey Dean & Luiz Andre Barroso -- "The Tail at Scale", Communications of the ACM, Vol. 56, No. 2 (2013), DOI `10.1145/2408776.2408794`: https://www.barroso.org/publications/TheTailAtScale.pdf

## 3. Failure Modes & Guardrails (`A74`)

- **Only Effective for Uncorrelated Tail Variability**: Hedging cannot fix
  correlated overload (e.g., a saturated shared database, global lock, or
  cluster-wide network congestion). Under correlated overload, duplicate
  requests amplify traffic and trigger retry storms.
- **Idempotency Requirement**: Only safe, read-only, or strictly idempotent
  operations may be hedged; hedging non-idempotent writes risks duplicate
  side effects.
- **Unbounded Hedging Causes Metastable Overload**: Every client must enforce a
  token-bucket hedge/retry budget (for example, capping hedges to <= 5-10% of
  active traffic) and automatically suspend hedging when backend error rates or
  queue depths rise.

## 4. Tail-Latency Design Guidelines for ID (`A75`)

1. **Defer Hedges to Dynamic p95 Latency and Propagate Cancellations**: Never
   fire simultaneous unthrottled duplicates across fan-out tiers; cancel the
   losing RPC immediately upon first response.
2. **Enforce a Strict Client-Side Hedge Budget**: Cap total hedged traffic
   (e.g., <= 5% of requests) and disable hedging when a circuit breaker or
   overload signal is active.
3. **Pair Fan-Out Queries with Canary Probes**: Gate expensive or
   user-supplied scatter-gather queries with a 1-2 shard canary probe before
   broadcasting across all partitions.
   | Pattern | Mechanism | Cost & Primary Benefit |
   | --- | --- | --- |
   | **Hedged Requests** | Wait a short delay (typically the 95th-percentile latency) before issuing a duplicate read to a second replica; use whichever finishes first and cancel the other | Cuts 99.9th-percentile latency dramatically with only ~5% extra load when deferred to p95 |
   | **Tied Requests** | Enqueue the request on two replicas simultaneously, tagging each with the peer's identity so whichever starts execution first immediately sends a cancellation to the peer's queue | Reduces queuing delay without waiting for a p95 timer, while capping wasted execution work |
   | **Canary Requests** | Probe 1-2 leaf servers before fanning out a new or untrusted query to all shards | Prevents a deterministic crash-inducing query from taking down every replica simultaneously |
   | **Micro-Partitions** | Assign many small partitions per physical machine rather than a 1:1 shard-to-host mapping | Smooths load imbalance and speeds recovery across remaining healthy nodes |
