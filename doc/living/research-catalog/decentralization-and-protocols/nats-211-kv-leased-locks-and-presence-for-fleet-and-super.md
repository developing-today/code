---
slug: nats-211-kv-leased-locks-and-presence-for-fleet-and-super
title: "Replacing Redis Sidecars with NATS 2.11+ KV Per-Message TTL Leases & Presence in Fleet and Super"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - nats-server-211-per-message-ttl-jetstream-kv-leases-presence-and-ephemeral-state-2026.md
---

# Replacing Redis Sidecars with `NATS 2.11+` KV Per-Message TTL Leases & Presence in `Fleet` and `Super`

## Starter Summary

Applies [`NATS Server 2.11+` `AllowMsgTTL` + `Nats-TTL` KV leases and expiration watchers](nats-server-211-per-message-ttl-jetstream-kv-leases-presence-and-ephemeral-state-2026.md) to `Fleet` worker task claims and `Super` live node presence.

## Key Questions for `r2` Promotion

1. **Rust `async-nats` Ergonomics**: Verify `Nats-TTL` header support and KV watcher reconnect semantics in `async-nats`.
2. **Lease Renewal Cadence**: Benchmark Raft write load for `15s`–`20s` heartbeat leases across 100+ `Fleet` workers.

## Primary Citations

- [Synadia Blog — Per-Message TTL in `NATS 2.11+` (Mar 9, 2026)](https://www.synadia.com/blog/per-message-ttl-nats-2-11)
