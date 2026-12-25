---
slug: nats-server-211-per-message-ttl-jetstream-kv-leases-presence-and-ephemeral-state-2026
title: "NATS Server 2.11+ (2025–2026): Per-Message TTL (Nats-TTL / never), JetStream KV Leased Locks, Real-Time Presence & Eliminating Redis Sidecars"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - nats-211-kv-leased-locks-and-presence-for-fleet-and-super.md
---

# `NATS Server 2.11+` (2025–2026): Per-Message TTL (`Nats-TTL` / `never`), JetStream KV Leased Locks, Real-Time Presence & Eliminating Redis Sidecars

## Summary

Prior to **`NATS Server 2.11`**, every message inside a JetStream stream or Key-Value bucket shared a single stream-wide `MaxAge`. With **`AllowMsgTTL: true`** and the **`Nats-TTL` header** (plus `Nats-TTL: never` to exempt specific items from stream `MaxAge`), `NATS 2.11+` natively supports **independent per-message and per-key expiration with real-time expiration watchers**—allowing `Fleet` and `Super` to replace separate Redis/etcd sidecars for sessions, crash-safe leased worker locks, and live IoT/node presence using one replicated NATS cluster.

## Architecture & Evolution

- **API Surface**:
  - Enable `AllowMsgTTL: true` in `StreamConfig` (or KV bucket config).
  - Attach `Nats-TTL: 20s` (or `KeyTTL()` in Go/client SDKs) on publish; omit to fall back to stream `MaxAge`, or pass `Nats-TTL: never` to persist indefinitely regardless of `MaxAge`.
- **Three Unblocked Ephemeral-State Patterns**:
  1. **Mixed-TTL Session & Token Stores**: Store 30-minute login sessions and 10-minute password-reset/device-pairing tokens in one KV bucket, with watchers reacting to expirations in real time.
  2. **Crash-Safe Leased Locks & Task Claims**: A worker claims a task with a `20s` `KeyTTL` and renews on heartbeat; if the worker crashes, the key auto-expires and another worker takes over with zero custom lock manager.
  3. **Zero-Polling Presence & Heartbeats**: Edge/homelab nodes refresh a `15s` TTL key; missed heartbeats fire an automatic "device offline" watcher event.

## Design Trade-Offs & Failure Modes

- **Stream-Level Opt-In Required**: `AllowMsgTTL: true` must be enabled on the stream/bucket; messages published with `Nats-TTL` to a stream without it will not get per-message expiration.
- **Not a Sub-Millisecond L1 Cache**: JetStream KV is Raft-replicated (great for durability, watches, and coordination), but ultra-hot single-node read caches still benefit from in-process memory (`moka`/LRU) in front of NATS KV.

## Cross-Platform, Wasm & Android Implications

- NATS clients (Rust `async-nats`, Go, TypeScript/WebSocket) work across Linux servers, edge leaf nodes, and browser/mobile WebSocket clients—making NATS KV presence + leases ideal for hybrid cloud/homelab `Fleet` meshes.

## Concrete Relevance to `developing-today/code`

- **Collapse Sidecar Infra**: Design **[`NATS 2.11+` KV leased locks & heartbeat presence for `Fleet` & `Super`](nats-211-kv-leased-locks-and-presence-for-fleet-and-super.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `NATS Server 2.11+` per-message TTL (`AllowMsgTTL: true`, `Nats-TTL` header, `Nats-TTL: never` override, fallback to stream `MaxAge`, KV `KeyTTL()` integration, and real-time expiration watchers for sessions, leased locks, and presence) are verified from `synadia.com/blog/per-message-ttl-nats-2-11` (Mar 9, 2026).

## Primary Citations

- [Synadia Blog — Per-Message TTL: Unlocking Ephemeral State Patterns in `NATS 2.11+` (Mar 9, 2026)](https://www.synadia.com/blog/per-message-ttl-nats-2-11)
