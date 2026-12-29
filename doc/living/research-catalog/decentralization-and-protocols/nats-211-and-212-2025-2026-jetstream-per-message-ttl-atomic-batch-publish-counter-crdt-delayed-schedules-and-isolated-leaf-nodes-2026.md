---
slug: nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026
title: "NATS Server 2.11 & 2.12 (2025–2026): JetStream Per-Message TTL (Nats-TTL), Atomic Batch Publishing (ADR-50), Distributed Counter CRDT (ADR-49), Delayed Schedules (ADR-51) & Isolated Leaf-Node Interest"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - nats-212-atomic-batch-and-ttl-leases-for-fleet-and-super.md
  - iroh-090-canary-and-10-roadmap-2025-2026-protocol-decoupling-irpc-rewritten-iroh-blobs-and-browser-wasm-milestones-2026.md
---

# `NATS Server 2.11` & `2.12` (2025–2026): JetStream Per-Message TTL (`Nats-TTL`), Atomic Batch Publishing (`ADR-50`), Distributed Counter CRDT (`ADR-49`), Delayed Schedules (`ADR-51`) & Isolated Leaf-Node Interest

## Summary

**`NATS Server 2.11`** and **`2.12`** (2025–2026) turn JetStream + NATS KV into a unified control-plane substrate capable of replacing separate Redis/TTL stores and cron schedulers: adding **per-message TTL (`Nats-TTL`)**, **single-stream atomic batch publishing (`ADR-50`)**, **distributed Counter CRDT streams (`ADR-49`)**, **delayed message scheduling (`ADR-51`)**, **async stream flushing** (after synchronous Raft commit), **elastic filestore pointers** for OOM protection, and **`isolate_leafnode_interest`** to stop east-west interest storms across large edge leaf-node fleets.

## Architecture & Key Capabilities

- **Per-Message TTL (`2.11+`, `Nats-TTL` / KV `KeyTTL`)**:
  - Every message or KV key carries its own deadline (`5s`, `30m`, `1h`, or `never` to override stream `MaxAge`), enabling login sessions, `20s` heartbeat task leases, and `15s` IoT presence watchers without separate databases or cron loops.
- **JetStream `2.12` Primitives**:
  - **Atomic Batch Publish (`AllowAtomicPublish`, `ADR-50`)**: Up to `1,000` messages per batch (`10s` inactivity timeout, `64`-char batch ID) committed all-or-nothing on `Nats-Batch-Commit:1` with optimistic sequence checks (supported in Go, Java, and Rust via `orbit.rs` `jetstream-extra`).
  - **Distributed Counter CRDT (`AllowMsgCounter`, `ADR-49`)**: Increment/decrement counters composable across stream mirroring and sourcing.
  - **Delayed Message Scheduling (`AllowMsgSchedules`, `ADR-51`)**: Native delayed publishing without external job queues.
- **Scale & Edge Leaf Nodes**:
  - **`isolate_leafnode_interest`**: Prevents wasted east-west subscription propagation between leaf nodes that only talk hub-and-spoke, plus live config-reload `disabled: true` for individual solicited leaf nodes.
  - **Async Stream Flushing + Elastic Filestore Pointers**: Persists synchronously to the Raft log first, then flushes stream files asynchronously while allowing GC to evict write-through caches under memory pressure.

## Design Trade-Offs & Failure Modes

- **Irreversible `AllowMsgTTL` Flag**: Once enabled on a stream (`--allow-msg-ttl`), the server refuses to turn it back off. Publishing `Nats-TTL` to a non-opted-in stream fails with **`err_code 10166`** (nothing stored).
- **Storage vs. Delivery Split**: Per-message TTL expires stored messages **even if no consumer has read them yet**—size TTLs above worst-case consumer lag.
- **Single-Stream Batch Scope & Downgrade Floor**: Atomic batches cannot span multiple streams; downgrading from `2.12` is only safe to **`v2.11.9+`** (which puts `2.12`-only streams offline instead of corrupting them).

## Concrete Relevance to `developing-today/code`

- **`Fleet` & `Super` Edge Control Plane**: Design **[`NATS 2.12` atomic batching, `Nats-TTL` worker leases, and `isolate_leafnode_interest` for `Fleet` & `Super`](nats-212-atomic-batch-and-ttl-leases-for-fleet-and-super.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `NATS 2.12` `AllowAtomicPublish` (`ADR-50`), `AllowMsgCounter` (`ADR-49`), `AllowMsgSchedules` (`ADR-51`), async stream flushing, elastic filestore pointers, `isolate_leafnode_interest`, `v2.11.9+` downgrade floor, `Nats-TTL` (`err_code 10166`, irreversible `AllowMsgTTL`, `Nats-TTL: never`), and `1,000`-message/`10s`-timeout batch limits + `orbit.rs` `jetstream-extra` are verified directly from `docs.nats.io`, `synadia.com`, and `qaze.app`.

## Primary Citations

- [NATS Docs — Upgrade to `NATS 2.12` (`ADR-49`/`50`/`51`, Async Flush, `isolate_leafnode_interest`)](https://docs.nats.io/release-notes/upgrade-to-2.12)
- [NATS Docs — JetStream Per-Message TTL (`Nats-TTL`, `err_code 10166`, Storage vs. Delivery)](https://docs.nats.io/learn/jetstream/message-ttl)
- [Synadia Blog — Per-Message TTL: Ephemeral State Patterns in `NATS 2.11+` (Mar 9, 2026)](https://www.synadia.com/blog/per-message-ttl-nats-2-11)
- [Qaze — `NATS 2.12` Atomic Batch Publishing Limits & `orbit.rs` Support (Nov 5, 2025)](https://qaze.app/blog/nats-batch-publish/)
