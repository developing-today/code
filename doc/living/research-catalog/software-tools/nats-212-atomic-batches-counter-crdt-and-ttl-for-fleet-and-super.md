---
slug: nats-212-atomic-batches-counter-crdt-and-ttl-for-fleet-and-super
title: "Using NATS 2.12 Atomic Batches, Counter CRDTs & Per-Message TTL in Fleet & Super"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - nats-211-to-212-jetstream-per-message-ttl-atomic-batches-counter-crdt-and-schedules-2026.md
---

# Using `NATS 2.12` Atomic Batches, Counter CRDTs & Per-Message TTL in `Fleet` & `Super`

## Starter Summary

Evaluates replacing Redis leases, custom cron timers, and multi-message job fan-out in `Fleet` & `Super` with [`NATS 2.11`–`2.12` JetStream per-message TTL, `ADR-50` atomic batches, `ADR-49` Counter CRDTs, and `ADR-51` delayed schedules](nats-211-to-212-jetstream-per-message-ttl-atomic-batches-counter-crdt-and-schedules-2026.md).

## Key Questions for `r2` Promotion

1. **`async-nats` Rust Support**: Verify `async-nats` client support for `Nats-TTL`, `AllowAtomicPublish`, and `AllowMsgSchedules`.
2. **Leaf-Node Counter Aggregation**: Test `AllowMsgCounter` mirroring from homelab Leaf Nodes to cloud hub.

## Primary Citations

- [NATS Docs — Upgrade to `NATS 2.12`](https://docs.nats.io/release-notes/upgrade-to-2.12)
