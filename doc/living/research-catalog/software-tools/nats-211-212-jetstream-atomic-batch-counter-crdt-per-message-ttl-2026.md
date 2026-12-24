---
slug: nats-211-212-jetstream-atomic-batch-counter-crdt-per-message-ttl-2026
title: "NATS 2.11 & 2.12 JetStream (2025–2026): Atomic Batch Publish (ADR-50), Counter CRDTs (ADR-49), Per-Message TTL & Isolated Leaf Nodes"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - nats-212-leaf-nodes-counter-crdt-fleet-telemetry.md
  - ../crosscutting/latency-ladder.md
---

# `NATS` `2.11` & `2.12` JetStream (2025–2026): Atomic Batch Publish (`ADR-50`), Counter CRDTs (`ADR-49`), Per-Message TTL & Isolated Leaf Nodes

## Summary

**NATS `2.11` and `2.12`** dramatically expanded JetStream from a durable message bus into a unified coordination, ephemeral-state, and edge-sync engine. Key additions include **Per-Message TTL** (`2.11`, eliminating separate Redis/TTL stores for sessions, leases, and presence), **Atomic Batch Publish** (`ADR-50`), **Distributed Counter CRDTs** (`ADR-49`), **Delayed Message Scheduling** (`ADR-51`), **async replicated stream flushing**, and **`isolate_leafnode_interest`** (`2.12`).

## Architecture & Evolution

- **`NATS 2.11` — Per-Message TTL (`AllowMsgTTL`)**:
  - Attaches an independent `Nats-TTL` header (`5s`, `30m`, `1h`, or `never` to outlive stream `MaxAge`) to individual stream messages and KV entries (`KeyTTL()`).
  - Unlocks three native patterns with real-time watches + Raft replication: **session/token stores**, **leased worker locks** (auto-expiring on crash), and **IoT/device presence heartbeats**.
- **`NATS 2.12` — JetStream Primitives & Performance**:
  - **Atomic Batch Publish (`AllowAtomicPublish`, `ADR-50`)**: Atomically commits $N$ messages with per-message consistency checks on replicated or non-replicated streams.
  - **Distributed Counter CRDT (`AllowMsgCounter`, `ADR-49`)**: Native increment/decrement CRDT streams that mirror and aggregate across clusters/leaf nodes.
  - **Delayed Message Scheduling (`AllowMsgSchedules`, `ADR-51`)**: Native scheduled/delayed publishing without external cron workers.
  - **Engine & Edge Scale**: **Async stream flushing** (writes commit synchronously to the Raft log while flushing to disk asynchronously), **elastic pointers** in filestore caches to prevent OOM under GC pressure, and **`isolate_leafnode_interest`** to prevent east-west subscription storms across large leaf-node fleets.

## Design Trade-Offs & Failure Modes

- **Three Sharp `AllowMsgTTL` Gotchas (`docs.nats.io`)**:
  1. **Irreversible Opt-In**: Enabling `AllowMsgTTL` on a stream cannot be turned back off.
  2. **Silent-Assumption Publish Rejection**: Sending `Nats-TTL` to a stream without `AllowMsgTTL` fails with `err_code 10166` (nothing is stored).
  3. **Storage vs. Delivery Split**: TTL counts down on the stored message regardless of consumer lag—a slow/down consumer loses expired messages unread.
- **Upgrade/Downgrade Floor**: Downgrading from `v2.12` requires **`v2.11.9+`** (which safely offlines streams using `2.12` features) and triggers a one-time stream state file rebuild on restart.

## Cross-Platform, Wasm & Android Implications

- Lightweight Go server runs effortlessly on x86_64/ARM64 edge nodes and homelab hardware, with WebSocket transport for browser/Wasm and mobile clients.

## Concrete Relevance to `developing-today/code`

- **Fleet Edge Coordination (`fleet`, `super`, `launchpad`)**: Use **[`NATS 2.12` `isolate_leafnode_interest` + `KeyTTL()` leases + `ADR-49` Counter CRDTs](nats-212-leaf-nodes-counter-crdt-fleet-telemetry.md)** to unify machine heartbeats, job leases, and distributed metrics without running a separate Redis cluster.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `NATS 2.12` features (`AllowAtomicPublish` `ADR-50`, `AllowMsgCounter` `ADR-49`, `AllowMsgSchedules` `ADR-51`, async replicated stream flushing, filestore elastic pointers, `partition(n)`/`random(n)` transforms, `isolate_leafnode_interest`, `v2.11.9+` downgrade floor) and `NATS 2.11` Per-Message TTL (`AllowMsgTTL` irreversible opt-in, `err_code 10166`, `Nats-TTL: never`, storage-vs-delivery expiration semantics, `KeyTTL()`) are verified from `docs.nats.io` and `synadia.com` (Mar 9, 2026).

## Primary Citations

- [NATS Docs — Upgrade to `NATS 2.12` (`ADR-49`/`50`/`51`, Async Flush & `isolate_leafnode_interest`)](https://docs.nats.io/release-notes/upgrade-to-2.12)
- [NATS Docs — Per-Message TTL (`AllowMsgTTL`, `err_code 10166` & Storage vs. Delivery)](https://docs.nats.io/learn/jetstream/message-ttl)
- [Synadia Blog — Per-Message TTL: Unlocking Ephemeral State Patterns in `NATS 2.11+` (Mar 9, 2026)](https://www.synadia.com/blog/per-message-ttl-nats-2-11)
