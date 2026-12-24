# Spec -- CDC / pub-sub consumer checkpointing and recovery-storm throttling (#27238)

Companion to the research supplement in this directory
(`README.md`, batch 21513-b295 Track A, Facebook Wormhole NSDI '15).
Binds any log-tailing replication, change-data-capture, or
cache-invalidation fanout pipeline built in this repo.

## Scope and divergence

Code search on 2026-12-24 found no datamarker/checkpointing
implementation and no Wormhole-style pub-sub layer in
`developing-today/code`; the only mention is this supplement. There
is no existing pipeline to retrofit. This spec is the contract the
first such pipeline must satisfy, so checkpointing and recovery
throttling are designed in rather than discovered during the first
recovery storm.

## Model

- **Tail the log, do not poll.** Publishers read the source system's
  transaction log (or equivalent ordered change stream) and emit
  normalized updates. Interposing on application writes, and
  periodic full-table polling, are both forbidden defaults: the
  first couples publisher availability to the write path, the
  second trades staleness against database load with no good
  setting. Exceptions need a recorded reason.
- **Flows are per (shard, subscriber).** Each pair is an independent
  flow with its own position, filters, and lag. One slow subscriber
  must never head-of-line block another subscriber on the same
  shard, and one hot shard must not starve the rest.
- **Delivery is at-least-once, in-order per shard.** Consumers must
  be idempotent or deduplicate on (shard, logical position).
  Exactly-once claims require a transactional consumer-side commit
  of offset-plus-effect and must be argued explicitly, not assumed.

## Checkpointing (datamarkers)

- The publisher periodically persists each subscriber's
  acknowledged log position (the datamarker). A recovering
  subscriber resumes from its last datamarker; updates after it are
  redelivered, updates before it are not.
- **Acknowledge only what is durable.** A subscriber may ack a
  position only after the effect of every update up to that
  position is durable on its side (applied and fsynced, or
  transactionally committed). Acking on receipt converts
  at-least-once into at-most-once on crash.
- **Checkpoint cadence is a budget, not a constant.** Persisting
  every ack is write amplification; persisting rarely makes
  recovery replay long. Declare per-pipeline: maximum replay window
  (time or bytes) a crash may cause, and derive the cadence from
  it. The datamarker store itself must survive publisher failover.
- **Logical positions, not physical offsets.** Positions must be
  meaningful across replicas: the same update has the same logical
  position no matter which replica's log it is read from, so a
  subscriber can fail over to a secondary publisher and resume
  without gaps or misalignment. Physical file offsets, LSNs that
  differ per replica, and wall-clock timestamps are not logical
  positions.
- **Filters live at the publisher.** Subscribers register filters
  (keys, tables, event types) and only matching updates cross the
  network. Filtering after fanout wastes exactly the bandwidth the
  system exists to save, and leaks data to subscribers that should
  not see it.

## Recovery-storm throttling

Steady state reads near the log tail and hits OS page cache.
Recovery is the dangerous mode: many subscribers seeking backward
to old datamarkers at once turn into cold random disk reads --
Wormhole's bursts (200 GB/s vs 35 GB/s steady state) were recovery
traffic, not growth. Any pipeline here must therefore treat
catch-up as a rate-limited resource:

- **Bound aggregate catch-up I/O.** The publisher enforces a global
  budget (bytes/sec and concurrent recovering flows) for
  behind-tail reads, separate from tail-following traffic. Tail
  traffic is never starved by recovery traffic.
- **Per-flow fairness.** A single lagging consumer gets a bounded
  share; it cannot monopolize the recovery budget and delay every
  other recovering subscriber. Lagging flows are scheduled
  round-robin or by declared priority, never first-come-unbounded.
- **Backpressure, not buffering.** When a subscriber falls behind,
  the publisher slows or pauses that flow and the datamarker simply
  stays behind; unbounded in-memory queues that convert lag into
  OOM are forbidden. Lag is a metric with an alert threshold, not a
  surprise.
- **Cold-start admission.** After a publisher or region outage,
  subscribers reconnecting en masse are admitted under the same
  recovery budget (jittered reconnect backoff on the subscriber
  side is required, not optional).
- **Too-far-behind is a declared state.** If a datamarker falls
  behind the retained log window, the flow cannot resume
  incrementally. The pipeline must detect this, surface it as an
  explicit resync-required state, and re-bootstrap from a snapshot
  plus log tail -- never silently skip the gap.

## Verification obligations

A pipeline claiming conformance demonstrates, in tests or a
recorded drill:

- [ ] Kill a subscriber mid-stream; on restart it resumes from its
      datamarker with no lost updates and duplicates only within
      the declared replay window.
- [ ] Fail the primary publisher; subscribers resume from a
      secondary at the same logical position.
- [ ] Stall one subscriber; other flows on the same shard keep
      tail latency, and the stalled flow's lag metric fires.
- [ ] Simulate mass recovery (many subscribers behind tail) and
      show aggregate catch-up I/O stays within the declared budget
      while tail traffic is unaffected.
- [ ] Age a datamarker past log retention and show the explicit
      resync-required path, not a silent gap.

Refs #27238, #21513, #18437, #20785.
