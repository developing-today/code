---
slug: nats-212-atomic-batch-and-ttl-leases-for-fleet-and-super
title: "Designing NATS 2.12 Atomic Batching, Nats-TTL Worker Leases & Isolated Leaf Nodes for Fleet & Super"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026.md
---

# Designing `NATS 2.12` Atomic Batching, `Nats-TTL` Worker Leases & Isolated Leaf Nodes for `Fleet` & `Super`

## Starter Summary

Applies [`NATS 2.11`–`2.12`'s `Nats-TTL` leases, `AllowAtomicPublish` (`ADR-50`), `AllowMsgCounter` (`ADR-49`), and `isolate_leafnode_interest`](nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026.md) to `Fleet` and `Super` control planes.

## Key Questions for `r2` Promotion

1. **Lease Sizing**: Define safe `KeyTTL` heartbeat intervals above worst-case `Fleet` worker lag.
2. **Rust Client**: Validate `orbit.rs` `jetstream-extra` atomic batch publish error handling (`err_code 10166`, `10s` timeout).

## Primary Citations

- [NATS Docs — Upgrade to `NATS 2.12`](https://docs.nats.io/release-notes/upgrade-to-2.12)
