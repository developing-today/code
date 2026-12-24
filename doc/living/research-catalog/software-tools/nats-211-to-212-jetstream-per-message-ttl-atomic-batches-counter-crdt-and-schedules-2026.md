---
slug: nats-211-to-212-jetstream-per-message-ttl-atomic-batches-counter-crdt-and-schedules-2026
title: "NATS 2.11–2.12 (2026): JetStream Per-Message TTL, Atomic Batch Publish (ADR-50), Distributed Counter CRDT (ADR-49) & Delayed Message Schedules (ADR-51)"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - nats-212-atomic-batches-counter-crdt-and-ttl-for-fleet-and-super.md
---

# `NATS 2.11`–`2.12` (2026): JetStream Per-Message TTL, Atomic Batch Publish (`ADR-50`), Distributed Counter CRDT (`ADR-49`) & Delayed Message Schedules (`ADR-51`)

## Summary

Across **`NATS Server 2.11` and `2.12`**, JetStream absorbed four stateful patterns that previously forced teams to bolt on Redis, cron daemons, or external databases: **per-message TTL** (`Nats-TTL` header + KV `KeyTTL()`, `2.11+`), **atomic multi-message batch publishing** (`AllowAtomicPublish`, `ADR-50`, `2.12`), **distributed Counter CRDT streams** (`AllowMsgCounter`, `ADR-49`, `2.12`), and **native delayed message scheduling** (`AllowMsgSchedules`, `ADR-51`, `2.12`).

## Architecture & Evolution

- **Per-Message TTL (`NATS 2.11+`, Mar 9, 2026 Synadia Guide)**:
  - Each message carries an independent `Nats-TTL` deadline (falling back to stream `MaxAge`, or `Nats-TTL: never` to live indefinitely).
  - Surfaces directly in **NATS Key-Value** (`KeyTTL()`), enabling ephemeral sessions, leases, and caches with live watches in the same single-binary broker.
- **Transactional & Stateful Primitives (`NATS 2.12`)**:
  - **Atomic Batch Publish (`ADR-50`, `AllowAtomicPublish`)**: Atomically commits $N$ messages into replicated or non-replicated streams with per-message consistency checks before commit.
  - **Distributed Counter CRDT (`ADR-49`, `AllowMsgCounter`)**: Native increment/decrement counter semantics that compose cleanly across stream **mirroring and sourcing** (multi-region/leaf-node edge aggregation!).
  - **Delayed Message Scheduling (`ADR-51`, `AllowMsgSchedules`)**: Native delayed/scheduled publishing without external timer queues.

## Design Trade-Offs & Failure Modes

- **Strict Mode & Downgrade Discipline (`2.12`)**: `NATS 2.12` enables stricter JetStream request validation (requiring up-to-date client libraries, with temporary `jetstream { strict: false }` escape hatch); downgrading _must_ target `v2.11.9+` (which safely offlines streams using `2.12`-only features and re-scans message blocks on first restart).

## Cross-Platform, Wasm & Android Implications

- Single-binary Go server (`amd64`/`arm64`) with first-class Rust (`async-nats`), WebSocket browser clients, and Leaf Nodes for homelab-to-cloud edge bridging.

## Concrete Relevance to `developing-today/code`

- **`Fleet` & `Super` Control Plane**: Evaluate **[`NATS 2.12` atomic batches, Counter CRDTs & per-message TTL for `Fleet` & `Super`](nats-212-atomic-batches-counter-crdt-and-ttl-for-fleet-and-super.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `NATS 2.11+` per-message TTL (`Nats-TTL`, `Nats-TTL: never`, KV `KeyTTL()`) and `NATS 2.12` features (`AllowAtomicPublish` / `ADR-50`, `AllowMsgCounter` / `ADR-49`, `AllowMsgSchedules` / `ADR-51`, `jetstream { strict: false }`, `>= v2.11.9` downgrade rule) are verified from `docs.nats.io/release-notes/upgrade-to-2.12` and `synadia.com/blog/per-message-ttl-nats-2-11` (Mar 9, 2026).

## Primary Citations

- [NATS Docs — Upgrade to `NATS 2.12` (`ADR-49`, `ADR-50`, `ADR-51` & Downgrade Rules)](https://docs.nats.io/release-notes/upgrade-to-2.12)
- [Synadia Blog — Per-Message TTL: Unlocking Ephemeral State Patterns in `NATS 2.11+` (Mar 9, 2026)](https://www.synadia.com/blog/per-message-ttl-nats-2-11)
