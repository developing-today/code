---
slug: nats-211-212-jetstream-ttl-atomic-counters-2026
title: "NATS Server 2.11–2.12 (2025–2026): Per-Message TTL, Atomic Batch Publish, CRDT Counters, and Delayed Scheduling"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - ../crosscutting/latency-ladder.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
  - iroh-090-blobs-irpc-webtransport-2026.md
---

# NATS Server `2.11`–`2.12` (2025–2026): Per-Message TTL, Atomic Batch Publish, CRDT Counters, and Delayed Scheduling

## Summary

Across **NATS Server `2.11` and `2.12`** (2025–2026), JetStream eliminated the most common reasons teams bolted Redis or custom cron workers onto a NATS deployment: **`2.11`** added **Per-Message TTL** (`Nats-TTL` / KV `KeyTTL()`), while **`2.12`** added **Atomic Batch Publish** (`AllowAtomicPublish`, ADR-50), **Distributed Counter CRDTs** (`AllowMsgCounter`, ADR-49), and **Delayed Message Scheduling** (`AllowMsgSchedules`, ADR-51)—turning a single static Go binary into a unified messaging, ephemeral-state, distributed-lock, and delayed-job fabric.

## Architecture & Evolution

- **Per-Message TTL (`2.11+`)**:
  - Previously, JetStream enforced only stream-wide `MaxAge`. Now every message or NATS KV entry can carry its own `Nats-TTL` header (or `Nats-TTL: never` to exempt it from stream `MaxAge`).
  - **Unlocked Native Patterns**:
    - _Session & Token Stores_: Mix 30-minute login sessions and 10-minute reset tokens in one KV bucket, with real-time watchers firing on expiration.
    - _Leased Locks & Task Claims_: Workers claim jobs with a 20-second `KeyTTL` and renew via heartbeat; crashed workers release locks automatically with zero deadlock-recovery code.
    - _Presence & Heartbeats_: Edge/IoT nodes refresh a 15-second TTL key; missed heartbeats automatically trigger an offline watcher event.
- **JetStream Stream Primitives (`2.12`)**:
  - **Atomic Batch Publish (`AllowAtomicPublish`, ADR-50)**: Commit $N$ messages atomically into replicated or non-replicated streams with pre-commit per-message consistency checks.
  - **Distributed Counter CRDT (`AllowMsgCounter`, ADR-49)**: Native increment/decrement counter streams that compose cleanly across stream mirroring and sourcing for multi-region/edge aggregation.
  - **Delayed Message Scheduling (`AllowMsgSchedules`, ADR-51)**: Native delayed/scheduled publishing without external timer loops or polling tables.
- **Operational Safety & Strict Mode**: `2.12` enforces stricter JetStream request validation (`jetstream { strict: false }` available as a temporary migration escape hatch). Downgrades are supported only to `v2.11.9+`, which detects `2.12`-only features and safely places affected streams/consumers into an offline/unsupported mode instead of corrupting state (at the cost of a one-time stream block re-scan on first restart).

## Design Trade-Offs & Failure Modes

- **Strict-Mode Client Skew**: Upgrading servers to `2.12` while running outdated NATS client libraries can trigger strict-mode rejections unless clients are upgraded first or `strict: false` is set temporarily.
- **Downgrade Floor (`>= 2.11.9`)**: Rolling back from `2.12` to `< 2.11.9` risks unsupported metadata handling; always stage `2.11.9+` as the rollback floor.
- **Not a Complex Query Engine**: NATS KV + Per-Message TTL replaces Redis for ephemeral keys/locks/presence, not SQL joins or graph queries.

## Cross-Platform, Wasm & Android Implications

- NATS Server runs as a tiny, dependency-free Go binary on Linux/macOS/Windows (`x86_64`/`arm64`, ideal for homelab/Nix/edge leaf nodes). Browser/Wasm and Android clients connect over WebSockets (`nats.ws`) or native TLS/QUIC-adjacent transports with JWT/NKey decentralized auth.

## Concrete Relevance to `developing-today/code`

- **Unified Control Plane for `fleet`, `super`, and `launchpad`**: NATS `2.12` replaces separate Redis + cron + job-queue infrastructure: machine watchdogs (`fleet`) can use 15-second `KeyTTL` presence keys, task runners can use leased KV locks + `AllowMsgSchedules`, and multi-node telemetry can aggregate via `AllowMsgCounter` CRDT streams.
- **Leaf-Node Homelab-to-Cloud Bridging**: NATS leaf nodes pair naturally with [Iroh](iroh-090-blobs-irpc-webtransport-2026.md) when bridging behind-NAT homelab machines to cloud edge relays.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: NATS `2.11` Per-Message TTL (`Nats-TTL`, `Nats-TTL: never`, KV `KeyTTL()`), NATS `2.12` `AllowAtomicPublish` (ADR-50), `AllowMsgCounter` (ADR-49), `AllowMsgSchedules` (ADR-51), strict mode, and the `v2.11.9+` safe downgrade rule are documented in official NATS 2.12 upgrade docs and Synadia's March 2026 engineering post.

## Primary Citations

- [Upgrade to NATS 2.12 — Official Release & Migration Notes](https://docs.nats.io/release-notes/upgrade-to-2.12)
- [Per-Message TTL: Unlocking Ephemeral State Patterns in NATS 2.11+ (Mar 9, 2026)](https://www.synadia.com/blog/per-message-ttl-nats-2-11)
